//! Optional liquid material charts. Keep ordinary water and the hardware
//! reflection pipeline on the same mip chain. One upload per GPU device.
use wgpu::{util::DeviceExt, *};

pub(super) struct Charts {
    view: TextureView,
    sampler: Sampler,
    pool: TextureView,
}

pub(super) fn enabled() -> bool {
    crate::looks::get().advanced_liquids
}

pub(super) fn extend_layout(entries: &mut Vec<BindGroupLayoutEntry>) {
    if !enabled() { return; }
    entries.push(BindGroupLayoutEntry {
        binding: 15,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2Array,
            multisampled: false,
        },
        count: None,
    });
    entries.push(BindGroupLayoutEntry {
        binding: 16,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    });
    entries.push(super::still_pool::layout());
}

impl Charts {
    pub(super) fn new(device: &Device, queue: &Queue) -> Option<Self> {
        if !enabled() { return None; }
        // Pigment, floating film, basalt, caustics, plasma, polished metal, frazil.
        const MAPS: &[u8; 7 * 1_398_100] = include_bytes!("currents.bin");
        let finer = super::fine::maps(MAPS);
        let (side, layers, mips, maps) = match &finer {
            Some(all) => (1024, 9, 11, all.as_slice()),
            None => (512, 7, 10, MAPS.as_slice()),
        };
        let texture = device.create_texture_with_data(
            queue,
            &TextureDescriptor {
                label: Some("liquid slope and pigment"),
                size: Extent3d { width: side, height: side, depth_or_array_layers: layers },
                mip_level_count: mips,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            },
            if finer.is_some() { util::TextureDataOrder::LayerMajor } else { util::TextureDataOrder::MipMajor },
            maps,
        );
        let view = texture.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("liquid wrap"),
            anisotropy_clamp: if finer.is_some() { 8 } else { 1 },
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        });
        Some(Self { view, sampler, pool: super::still_pool::art(device, queue) })
    }

    pub(super) fn bind<'a>(&'a self, entries: &mut Vec<BindGroupEntry<'a>>) {
        entries.push(BindGroupEntry { binding: 15, resource: BindingResource::TextureView(&self.view) });
        entries.push(BindGroupEntry { binding: 16, resource: BindingResource::Sampler(&self.sampler) });
        entries.push(BindGroupEntry { binding: 17, resource: BindingResource::TextureView(&self.pool) });
    }
}

// Replace complete expressions at shader construction only. If a
// future module changes a hook, leave the original complete shader intact.
pub(super) fn shade(source: String) -> String {
    if !enabled() { return source; }
    let mut dst = source.replace("\r\n", "\n");
    for (from, to) in [
        (r#"sludge_x(c, p, view, dist, fp, jit, uv0, w.flows[slot].x)"#,r#"slurry(p,view,dist,fp,jit,uv0,w.flows[slot].x)"#),
        (r#"let n = normalize(vec3<f32>(-s, 1.0));

	// Heat shimmer:"#,r#"let stone = magma_map(p.xy,t,fp);
    let n = normalize(vec3f(-s-stone.xy,1.));

    // Heat shimmer:"#),
        (r#"let pl = lava_plates((p.xy - LAVA_FLOW * t) * LAVA_PLATE + warp * 2.0, t);"#,r#"let crust_shape = lava_plates((p.xy-LAVA_FLOW*t)*LAVA_PLATE+warp*2.+stone.xy*.71,t);
    let pl = vec2f(crust_shape.x-.15*stone.a,crust_shape.y);
    molten *= .675+.53*stone.b+.28*stone.a;"#),
        (r#"crust = mix(crust, base * 0.2, hem * hem * (1.0 - far));"#,r#"crust = mix(crust, base * 0.2, hem * hem * (1.0 - far));
    crust += base*(.021*stone.b+.29*stone.a*stone.a);"#),
        (r#"let n = normalize(vec3<f32>(-slope, 1.0));"#,r#"let fluid = foundry_map(p.xy,t,fp,metal);
    let n = normalize(vec3f(-slope-fluid.xy,1.));"#),
        (r#"let base = to_linear(textureSampleLevel(scene, lsamp, sample_uv, 0.0).rgb);"#,r#"let raw = to_linear(textureSampleLevel(scene,lsamp,sample_uv,0.).rgb);
    var base=raw*(.764+.46*fluid.b+.41*fluid.a)+vec3f(.15*luma(raw))*fluid.a;
    if(metal){base=alloyFold(p.xy,t,fp,fluid,raw);}"#),
        (r#"var rs = rw * (w.look.x * select(1.0, COLD_SWELL, iced)) + rg.xy;"#,r#"flow_view=vec3f(-normalize(view.xy+vec2f(1e-5,0.)),max(.2,view.z));
    let current = brine_map(q*sc,time*select(1.,.51,iced),fp*sc,iced);
    var rs = rw*(w.look.x*select(1.,COLD_SWELL,iced))+rg.xy;
    if(!frozen){ rs+=current.xy; }"#),
        (r#"var base = to_linear(textureSampleLevel(scene, lsamp, uv, 0.0).rgb);"#,r#"var base = to_linear(textureSampleLevel(scene,lsamp,uv,0.).rgb);
    if(!frozen){
        base *= 1.+current.b;
        base += mix(base,vec3f(luma(base)),.51)*current.a;
    }"#),
        (r#"var rs = ripple(p.xy, time, fp * (1.0 + FAR_RIPPLE * smoothstep(FAR_FROM, FAR_TO, dist))) * w.look.x * 0.7;"#,r#"let lower = brine_map(p.xy,time,fp,false);
    var rs = ripple(p.xy,time,fp*(1.+FAR_RIPPLE*smoothstep(FAR_FROM,FAR_TO,dist)))*w.look.x*.7+lower.xy;"#),
    ] {
        let Some(at) = dst.find(from) else {
            eprintln!("liquids: missing material expression {from}");
            return source;
        };
        dst.replace_range(at..at+from.len(), to);
    }
    dst.push('\n');
    dst.push_str(&super::fine::brine(include_str!("currents.wgsl")));
    super::lava_far::shade(&mut dst);
    super::still_pool::shade(&mut dst);
    dst
}

impl super::WaterFx {
    pub(in crate::viewer) fn flow_textures(&self) -> Option<(&TextureView, &Sampler)> {
        self.charts.as_ref().map(|m| (&m.view, &m.sampler))
    }
}
