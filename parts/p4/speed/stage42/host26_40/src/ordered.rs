use super::*;
#[path = "pool_source.rs"]
mod pool_source;
#[path = "sea.rs"]
mod sea;

/// Stream two lists of triangle vertices, 48 bytes each. No sorting or batching across order.
#[derive(Clone)]
pub struct Ordered {
    buffer: Buffer,
    water: u32,
    total: u32,
    /// What touches the water (`hero_water.wgsl`), written every picture.
    hero: Buffer,
    device: Device,
}
/// The bytes of `hero_water.wgsl` HeroWater.
pub const HERO_BYTES: usize = 16 * (3 + 96 + 128);
/// RAC_HERO_WATER=0: the water shaders without wakes and rings (find-out).
fn hero_on() -> bool {
    std::env::var("RAC_HERO_WATER").as_deref() != Ok("0") && std::env::var("RAC_LIQUID_RT").as_deref() != Ok("0")
}
impl Ordered {
    pub(crate) fn has_pool(&self)->bool { self.water != 0 }
    pub fn new(device: &Device, capacity: u32) -> Self {
        Self {
            buffer: alloc(
                device,
                48 * capacity.max(1) as u64,
                BufferUsages::VERTEX | BufferUsages::COPY_DST,
            ),
            water: 0,
            total: 0,
            hero: alloc(device, HERO_BYTES as u64, BufferUsages::UNIFORM | BufferUsages::COPY_DST),
            device: device.clone(),
        }
    }
    pub fn touch(&self, q: &Queue, rows: &[u8]) {
        assert_eq!(rows.len(), HERO_BYTES);
        q.write_buffer(&self.hero, 0, rows);
    }
    fn hero_group(&self, p: &RenderPipeline) -> Option<BindGroup> {
        hero_on().then(|| group(&self.device, &p.get_bind_group_layout(1), vec![(0, self.hero.as_entire_binding())]))
    }
    pub fn upload(&mut self, q: &Queue, pool: &[[f32; 12]], effects: &[[f32; 12]]) {
        let n = pool.len() + effects.len();
        assert!(
            n as u64 * 48 <= self.buffer.size() && pool.len() % 3 == 0 && effects.len() % 3 == 0
        );
        self.water = pool.len() as u32;
        self.total = n as u32;
        if !pool.is_empty() {
            q.write_buffer(&self.buffer, 0, bytemuck::cast_slice(pool));
        }
        if !effects.is_empty() {
            q.write_buffer(
                &self.buffer,
                48 * self.water as u64,
                bytemuck::cast_slice(effects),
            );
        }
    }
}
/// The lake's depth for everything drawn after it, seen `RAC_POOL_SEAL` pixels lower on the screen (1 / distance grows by a constant),
/// so a little nearer than the plane. The final picture works out each pixel's place from this depth without the upscaler's jitter, up to
/// half a pixel off; exactly on the plane that place fell above or below the water by chance, and the sky shader's own far lake, which
/// belongs only where the ground lies under the plane, came and went over the whole surface with single pictures.
/// Two pixels: half from the jitter, half from the nearest point taken, and room to spare (one still let single pictures through).
fn seal_source() -> String {
    let lift=std::env::var("RAC_POOL_SEAL").ok().and_then(|v|v.parse::<f32>().ok()).filter(|v|v.abs()<=64.).unwrap_or(2.);
    format!("{}\n@vertex fn seal_vertex(@location(0) a:vec4f,@location(1) b:vec4f,@location(2) c:vec4f)->Vary{{
 var o=place(a,b,c);
 let pixel=2.*cam.u.w/vec2f(2560.,1440.).y;
 o.clip.z+=cam.params[7].w*pixel*({lift:?})/max(.25,cam.eye.z-a.z)*o.clip.w;
 return o;
}}
@fragment fn pool_z(v:Vary){{if(v.color.a<=0. || cam.eye.z<=v.w.z+.01){{discard;}}}}",
        // The same corner as the lake's own pass, as a function: an entry point cannot be called.
        include_str!("../ordered.wgsl").replace("@vertex fn vertex(@location(0) a:vec4f,@location(1) b:vec4f,@location(2) c:vec4f)","fn place(a:vec4f,b:vec4f,c:vec4f)"))
}
pub(super) struct Composite {
    sea: Option<sea::Sea>,
    water: (RenderPipeline, BindGroup),
    effects: (RenderPipeline, BindGroup),
    seal: Option<(RenderPipeline, BindGroup)>,
}
impl Composite {
    fn pipeline(d: &Device, entry: &str) -> RenderPipeline {
        let shader = crate::programs::shader(d, ShaderModuleDescriptor {
            label: Some("ordered"),
            source: ShaderSource::Wgsl(fx_visibility::pool(crate::water_fine::pool(pool_source::shader()))),
        });
            let pipeline = crate::programs::render(d, &RenderPipelineDescriptor {
                label: Some(entry),
                layout: None,
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[Some(VertexBufferLayout {
                        array_stride: 48,
                        step_mode: VertexStepMode::Vertex,
                        attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4],
                    })],
                },
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(ColorTargetState {
                        format: TextureFormat::Rgba16Float,
                        blend: Some(if entry == "pool" {
                            BlendState {
                                color: BlendState::PREMULTIPLIED_ALPHA_BLENDING.color,
                                alpha: BlendComponent {
                                    src_factor: BlendFactor::One,
                                    dst_factor: BlendFactor::Zero,
                                    operation: BlendOperation::ReverseSubtract,
                                },
                            }
                        } else {
                            BlendState::PREMULTIPLIED_ALPHA_BLENDING
                        }),
                        write_mask: if entry == "pool" {
                            ColorWrites::ALL
                        } else {
                            ColorWrites::COLOR
                        },
                    })],
                }),
                primitive: Default::default(),
                multisample: Default::default(),
                depth_stencil: None,
                multiview_mask: None,
                cache: None,
            });
        pipeline
    }
    // The host can still submit translucent surfaces after the fast pass.
    // Give them the resolved surface depth rather than the lake bed. The
    // reverse view, looking up from under the water, stays transparent.
    fn seal_enabled() -> bool {
        std::env::var("RAC_R10_WATER_Z").as_deref()!=Ok("0")
    }
    fn seal_pipe(d:&Device) -> RenderPipeline {
            let code=crate::programs::shader(d, ShaderModuleDescriptor {
                label: Some("pool coverage"),
                source: ShaderSource::Wgsl(seal_source().into()),
            });
            let pipe=crate::programs::render(d, &RenderPipelineDescriptor {
                label:Some("pool coverage"),layout:None,
                vertex:VertexState { module:&code,entry_point:Some("seal_vertex"),compilation_options:Default::default(),
                    buffers:&[Some(VertexBufferLayout { array_stride:48,step_mode:VertexStepMode::Vertex,
                        attributes:&vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4] })] },
                fragment:Some(FragmentState { module:&code,entry_point:Some("pool_z"),
                    compilation_options:Default::default(),targets:&[] }),
                primitive:Default::default(),multisample:Default::default(),multiview_mask:None,cache:None,
                depth_stencil:Some(DepthStencilState { format:TextureFormat::Depth32Float,
                    depth_write_enabled:Some(true),depth_compare:Some(CompareFunction::Greater),
                    stencil:Default::default(),bias:Default::default() }),
            });
        pipe
    }
    pub(super) fn boot(d: &Device) {
        sea::Sea::pipeline(d);
        for entry in ["pool", "fx"] { Self::pipeline(d,entry); }
        if Self::seal_enabled() { Self::seal_pipe(d); }
    }

    pub(super) fn new(
        d: &Device,
        uniform: &Buffer,
        depth: &TextureView,
        lamps: &Buffer,
        tlas: &Tlas,
        attrs: &Buffer,
        library: &TextureView,
        sampler: &Sampler,
        images: &TextureView,
        sea: bool,
        charts: Option<(&TextureView,&Sampler)>,
    ) -> Self {
        let neutral=charts.is_none().then(||library.texture().create_view(&TextureViewDescriptor {
            dimension:Some(TextureViewDimension::D2Array),
            array_layer_count:Some(1),
            ..Default::default()
        }));
        let (flow,repeat)=charts.unwrap_or_else(||(neutral.as_ref().unwrap(),sampler));
        let make = |entry: &str| {
            let pipeline = Self::pipeline(d,entry);
            let mut bind = vec![
                (0, uniform.as_entire_binding()),
                (1, BindingResource::TextureView(depth)),
                (2, lamps.as_entire_binding()),
                (6, BindingResource::Sampler(sampler)),
            ];
            if entry == "pool" {
                bind.extend([
                    (3, tlas.as_binding()),
                    (4, attrs.as_entire_binding()),
                    (5, BindingResource::TextureView(library)),
                    (8, BindingResource::TextureView(flow)),
                    (9, BindingResource::Sampler(repeat)),
                ]);
            } else {
                bind.push((7, BindingResource::TextureView(images)));
            }
            let bg = group(d, &pipeline.get_bind_group_layout(0), bind);
            (pipeline, bg)
        };
        // Keep the sampled background depth intact until the last resolve.
        let seal=(!sea && Self::seal_enabled()).then(|| {
            let pipe = Self::seal_pipe(d);
            let bind=group(d,&pipe.get_bind_group_layout(0),vec![(0,uniform.as_entire_binding())]);
            (pipe,bind)
        });
        let sea=sea.then(||sea::Sea::new(d,uniform,depth,lamps,tlas,attrs,library,sampler,flow,repeat));
        Self { seal,sea,
            water: make("pool"),
            effects: make("fx"),
        }
    }
    pub(super) fn draw(
        &self,
        e: &mut CommandEncoder,
        out: &TextureView,
        stream: &Ordered,
        water: bool,
    ) {
        let range = if water {
            0..stream.water
        } else {
            stream.water..stream.total
        };
        if range.is_empty() {
            return;
        }
        if water {
            if let Some(sea)=&self.sea {
                sea.draw(e,out,&stream.buffer,stream.hero_group(sea.pipe()));
                return;
            }
        }
        let (p, b) = if water { &self.water } else { &self.effects };
        let touch = if water { stream.hero_group(p) } else { None };
        let mut pass = e.begin_render_pass(&RenderPassDescriptor {
            label: Some(if water {
                "pool"
            } else {
                "ordered transparency"
            }),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: out,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(p);
        pass.set_bind_group(0, b, &[]);
        if let Some(g) = &touch { pass.set_bind_group(1, g, &[]); }
        pass.set_vertex_buffer(0, stream.buffer.slice(..));
        pass.draw(range, 0..1);
    }
    pub(super) fn seal(&self,e:&mut CommandEncoder,depth:&TextureView,stream:&Ordered) {
        let Some((pipe,bind))=&self.seal else{return};
        if stream.water==0 || self.sea.is_some() {return;}
        let mut pass=e.begin_render_pass(&RenderPassDescriptor {
            label:Some("pool coverage"),color_attachments:&[],
            depth_stencil_attachment:Some(RenderPassDepthStencilAttachment {
                view:depth,depth_ops:Some(Operations {load:LoadOp::Load,store:StoreOp::Store}),stencil_ops:None,
            }),..Default::default()
        });
        pass.set_pipeline(pipe);
        pass.set_bind_group(0,bind,&[]);
        pass.set_vertex_buffer(0,stream.buffer.slice(..));
        pass.draw(0..stream.water,0..1);
    }
}
