//! Exact integer lattice for the studio cloud shader. No density, light,
//! camera, time or history in this table. Misses run the original hash.
use wgpu::{BindGroupEntry, BindGroupLayoutEntry, Buffer, Device};
const SIDE: u32 = 128;
const BYTES: u64 = 16 * 128 * 128 * 129;
const EXPECTED: &str = r#"fn cf_hash(a:vec4u)->vec4f {
    var x=a^(a>>vec4u(16u));
    x=x*vec4u(0x7feb352du);
    x=x^(x>>vec4u(15u));
    x=x*vec4u(0x846ca68bu);
    x=x^(x>>vec4u(16u));
    return vec4f(x)*2.32830643e-10;
}
fn cf_field(q:vec3f)->f32 {
    let a=vec3i(floor(q));
    let f=fract(q);
    let s=f*f*(3.-2.*f);
    let word=u32(a.x+4529*a.y+107189*a.z);
    let keys=vec4u(word)+vec4u(0u,1u,4529u,4530u);
    let c=mix(cf_hash(keys),cf_hash(keys+vec4u(107189u)),s.z);
    let v=mix(c.xz,c.yw,s.x);
    return mix(v.x,v.y,s.y);
}
"#;
const LOOKUP: &str = r#"
@group(0) @binding(14) var<storage, read> cf_lattice: array<vec4u>;
fn cf_corners(a:vec3i,keys:vec4u,t:f32)->vec4f {
    if(all(vec3u(a)<vec3u(128u))){
        let i=u32(a.x)+128u*(u32(a.y)+128u*u32(a.z));
        let lo=vec4f(cf_lattice[i])*2.32830643e-10;
        let hi=vec4f(cf_lattice[i+16384u])*2.32830643e-10;
        return mix(lo,hi,t);
    }
    return mix(cf_hash(keys),cf_hash(keys+vec4u(107189u)),t);
}
"#;

pub(super) fn shader(src: String, enabled: bool) -> String {
    if !enabled {
        return src;
    }
    let normalized = src.replace("\r\n", "\n");
    if !normalized.contains(EXPECTED) {
        return src;
    }
    let mut result = normalized.replacen(
        "let c=mix(cf_hash(keys),cf_hash(keys+vec4u(107189u)),s.z);",
        "let c=cf_corners(a,keys,s.z);",
        1,
    );
    result.push_str(LOOKUP);
    result
}

fn hash(mut x: u32) -> u32 {
    x = (x ^ (x >> 16)).wrapping_mul(0x7feb352d);
    x = (x ^ (x >> 15)).wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}

pub(super) fn make(device: &Device) -> Option<Buffer> {
    if crate::devtune::f32("s09_lattice", 0.) <= 0.5 {
        return None;
    }
    let limits = device.limits();
    if limits.max_storage_buffers_per_shader_stage == 0
        || u64::from(limits.max_storage_buffer_binding_size) < BYTES
        || limits.max_buffer_size < BYTES
        || limits.max_bindings_per_bind_group < 15
    {
        return None;
    }
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("cloud integer corners"),
        size: BYTES,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: true,
    });
    {
        let mut memory = buf.slice(..).get_mapped_range_mut().ok()?;
        let mut data = vec![[0u32; 4]; (BYTES / 16) as usize];
        for (i, dst) in data.iter_mut().enumerate() {
            let i = i as u32;
            let xyz = [i % SIDE, (i / SIDE) % SIDE, i / (SIDE * SIDE)];
            let w = xyz[0] + 4529 * xyz[1] + 107189 * xyz[2];
            *dst = [w, w + 1, w + 4529, w + 4530].map(hash);
        }
        memory.copy_from_slice(bytemuck::cast_slice(&data));
    }
    buf.unmap();
    Some(buf)
}

pub(super) fn layout() -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding: 14,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
pub(super) fn entry(buf: &Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding: 14,
        resource: buf.as_entire_binding(),
    }
}
