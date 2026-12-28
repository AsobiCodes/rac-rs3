//! Planes drawn by the atmosphere shader live outside the normal water
//! draw list. Share its flow atlas, live scene and TLAS in the final pass.
//! The material-only and hardware variants are both created during boot.
use crate::viewer::{pipe_guard, registry, scene_msaa::msaa, waterfx::WaterFx};
use wgpu::*;

pub(super) struct Shores {
    pub(super) neutral_matches: bool,
    maps: BindGroup,
    plain: RenderPipeline,
    rays: Option<RenderPipeline>,
}

fn replace(src: &mut String, before: &str, after: &str) -> Option<()> {
    let pos = src.find(before)?;
    if src[pos + before.len()..].contains(before) { return None; }
    src.replace_range(pos..pos + before.len(), after);
    Some(())
}

fn source(mut text: String, ordinary: Option<[u8; 32]>) -> Option<(String, bool)> {
    text = text.replace("\r\n", "\n");
    // All variants share the one post uniform. A neutral pass sets both
    // curve coefficients to zero and never evaluates the power function.
    replace(&mut text, "let x = pow(max(c, vec3<f32>(0.0)), vec3<f32>(k.x));",
        "if(k.x<=0.){return c;}\n\tlet x = pow(max(c, vec3<f32>(0.0)), vec3<f32>(k.x));")?;
    replace(&mut text, "let b=p.cam[2].xyz;\n    let c=p.cam[3].xyz;",
        r#"let reflected=shore_trace(surface,dir,foot);
    if(reflected.w>0.){return mix(missingLight,reflected.rgb,reflected.w);}
    let b=p.cam[2].xyz;
    let c=p.cam[3].xyz;"#)?;
    // Salt flats, open river and marsh. Keep their individual wind,
    // pigment, shore, and atmospheric attenuation. Resolve only one ray.
    for (old, new) in [
        ("let slope=.342*a.xy+", "let salt=brine_map(onPlane.xy,time,width,false);\n    let slope=salt.xy+.342*a.xy+"),
        ("let lit=mix(water,glint,", "let lit=mix(water*(1.+salt.b+.61*salt.a),glint,"),
        ("let slope=.227*a.xy+", "let channel=brine_map(point.xy,time,foot,false);\n    let slope=channel.xy+.227*a.xy+"),
        ("let lit=mix(deep,gloss,", "let lit=mix(deep*(1.+channel.b+.62*channel.a),gloss,"),
        ("let slope=.199*ripple.xy+", "let marsh=brine_map(point.xy,seconds,foot,false);\n    let slope=marsh.xy+.199*ripple.xy+"),
        ("let beneath=mix(deep,src*vec3f(", "let beneath=mix(deep*(1.+marsh.b+.56*marsh.a),src*vec3f("),
        // Offshore scenery beyond solid geometry. If the main pass already
        // shaded the sea keep that light, without casting twice at this pixel.
        ("let wave=normalize(vec3f(.24*(bends-.5),.107*w+.18*(roll-.5),1.));",
         r#"let reach=distance(pos,p.cam[0].xyz);
    let foot=p.proj.y*2.*p.size.w*reach/max(.043,-ray.z);
    let tide=brine_map(pos.xy,p.extra.z,foot,dim==1u);
    let wave=normalize(vec3f(tide.xy+vec2f(.24*(bends-.5),.107*w+.18*(roll-.5)),1.));"#),
        ("return mix(deep,sky,.119+.608*rim)+glare+foam;",
         r#"var mirror=sky;
    if(reach<168. && ray.z<0.){
        let hit=shore_trace(pos,rv,foot);
        mirror=mix(sky,hit.rgb,hit.w*(1.-smoothstep(102.,168.,reach)));
    }
    return mix(deep*(1.+tide.b+.57*tide.a),mirror,.119+.608*rim)+glare+foam;"#),
        ("at_open_water(spot:vec3f,ray:vec3f,dist:f32,sunDir:vec3f,glow:vec3f)",
         "at_open_water(spot:vec3f,ray:vec3f,dist:f32,sunDir:vec3f,glow:vec3f,shaded:bool)"),
        ("at_open_water(point,ray,reach,sunDir,glow)", "at_open_water(point,ray,reach,sunDir,glow,wet)"),
        ("at_open_water(plane,ray,reach,azimuth,skyHue)", "at_open_water(plane,ray,reach,azimuth,skyHue,true)"),
        ("let slope=(wave0+turbulence)*", "let coat=brine_map(spot.xy,sec,foot,false);\n    let slope=coat.xy+(wave0+turbulence)*"),
        ("let windsea=mix(scatter,sky,.035+.715*f)+spark+spindrift;",
         r#"var horizonLight=sky;
    if(!shaded && dist<164.){
        let hit=shore_trace(spot,rv,foot);
        horizonLight=mix(sky,hit.rgb,hit.w*(1.-smoothstep(91.,164.,dist)));
    }
    let windsea=mix(scatter*(1.+coat.b+.58*coat.a),horizonLight,.035+.715*f)+spark+spindrift;"#),
        ("let strength=.026+.483*(1.-smoothstep(26.,103.,reach));",
         "let strength=.185+.357*(1.-smoothstep(26.,103.,reach));"),
        ("let light=max(vec3f(.0),waves+extra);",
         "let light=max(vec3f(.0),mix(waves,surface,.29-.16*mist)+extra);"),
    ] { replace(&mut text, old, new)?; }
    let neutral_matches = super::shore_visible::matches(&text, ordinary);
    let (brine, _) = include_str!("../waterfx/currents.wgsl").split_once("fn magma_map(")?;
    text.push('\n');
    text.push_str(&crate::viewer::waterfx::fine::brine(brine).replace("@group(0)", "@group(1)"));
    Some((text, neutral_matches))
}

fn hardware(mut src: String) -> Option<String> {
    let rays = crate::viewer::waterfx::fine::rays();
    let (hit, _) = rays.split_once("fn liq_gloss(")?;
    src.insert_str(0, "enable wgpu_ray_query;\n");
    src.push('\n');
    src.push_str(&hit.replace("@group(1)", "@group(2)").replace("w.size.xy", "p.size.xy"));
    src.push_str(include_str!("shore.wgsl"));
    Some(src)
}

fn pipeline(device: &Device, name: &'static str, text: String, vertex: &'static str, format: TextureFormat, groups: &[Option<&BindGroupLayout>]) -> Option<RenderPipeline> {
    pipe_guard::optional(device, name, || {
        let label=Some(name);
        let layout=registry::layout(device, &PipelineLayoutDescriptor {
            label, bind_group_layouts: groups, immediate_size: 0,
        });
        let shader=registry::shader(device, ShaderModuleDescriptor {
            label, source: ShaderSource::Wgsl(crate::devtune::wgsl(name, text.into())),
        });
        registry::render(device, &RenderPipelineDescriptor {
            label, layout: Some(&layout),
            vertex: VertexState {
                module: &shader, entry_point: Some(vertex),
                compilation_options: Default::default(), buffers: &[],
            },
            fragment: Some(FragmentState {
                module: &shader, entry_point: Some("fs_comp_grade"), compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {format, blend: None, write_mask: ColorWrites::ALL})],
            }),
            primitive: Default::default(), depth_stencil: None,
            multisample: MultisampleState { count: msaa(), ..Default::default() },
            multiview_mask: None, cache: None,
        })
    })
}

impl Shores {
    pub(super) fn new(device: &Device, post: &super::Post, water: &WaterFx) -> Option<Self> {
        if pipe_guard::off(pipe_guard::Effect::Post) || pipe_guard::off(pipe_guard::Effect::Water) { return None; }
        let (view, sampler)=water.flow_textures()?;
        let text=crate::viewer::studio::post_source(super::graded_post_shader());
        if !text.contains("fn at_salt_reflection(") { return None; }
        let eligible=post.film_anchor && super::anchor::recognized(&text,true);
        let Some((mut text,neutral_matches))=source(super::lattice::shader(text, post.lattice.is_some()), post.known_shore_film) else {
            eprintln!("liquids: custom sky has different surface hooks, keeping that sky");
            return None;
        };
        let active=eligible && super::Post::project_film(&mut text);
        let vertex=super::anchor::entry("fs_comp_grade",active);
        let neutral_matches=neutral_matches && active==post.film_anchor;
        let text=super::glare::source(text, &post.glare);
        let resource = |binding, ty| BindGroupLayoutEntry {
            binding, ty, count: None, visibility: ShaderStages::FRAGMENT,
        };
        let label=Some("shoreline materials");
        let chart=registry::group(device, &BindGroupLayoutDescriptor {
            label, entries: &[
                resource(15, BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2Array, multisampled: false,
                }),
                resource(16, BindingType::Sampler(SamplerBindingType::Filtering)),
            ],
        });
        let maps=device.create_bind_group(&BindGroupDescriptor {
            label, layout: &chart, entries: &[
                BindGroupEntry { binding: 15, resource: BindingResource::TextureView(view) },
                BindGroupEntry { binding: 16, resource: BindingResource::Sampler(sampler) },
            ],
        });
        let fallback="\nfn shore_trace(point:vec3f,ray:vec3f,foot:f32)->vec4f{return vec4f(0.);}\n";
        let plain=pipeline(device, "shore materials", text.clone()+fallback, vertex, post.format,
            &[Some(&post.layout), Some(&chart)])?;
        let rays=water.liquid_layout().and_then(|rt| pipeline(device, "shore reflections", hardware(text)?, vertex, post.format,
            &[Some(&post.layout), Some(&chart), Some(rt)]));
        eprintln!("liquids: shoreline materials ready, hardware reflections {}", rays.is_some());
        Some(Self { neutral_matches, maps, plain, rays })
    }

    pub(super) fn select(&self, pass: &mut RenderPass<'_>, water: &WaterFx) {
        if let (Some(pipe), Some(view))=(&self.rays, water.liquid_group()) {
            pass.set_pipeline(pipe);
            pass.set_bind_group(2, view, &[]);
        } else {
            pass.set_pipeline(&self.plain);
        }
        pass.set_bind_group(1, &self.maps, &[]);
    }
}
