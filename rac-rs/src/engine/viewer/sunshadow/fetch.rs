//! Fully posed, solid casters can use the current frame's pose as a vertex
//! stream directly. An indexed draw supplies model_start + local. Add
//! pose_start - model_start once via base_vertex, and use first_instance
//! to fetch placement from that same slot's PropInst. No staging copy.
use crate::viewer::gpuskin::{KIND_ACTOR, KIND_PROP, KIND_CAST, PoseEntry, PropInst};

pub(super) type Streams<'a> = (&'a wgpu::Buffer, &'a wgpu::Buffer);
pub(super) type Pipes = [wgpu::RenderPipeline; 2];

pub(super) fn available(d: &wgpu::Device) -> bool {
    crate::devtune::f32("shadow_fetch", 0.) > 0.5
        && std::env::var_os("RAC_WGSL_DIR").is_none()
        && d.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE)
}

pub(super) const VERTEX: &str = r#"
@vertex fn vs_sh_actor_stream(@location(0) q: vec3f, @location(1) nn: vec3f,
    @location(5) offset: vec3f) -> @builtin(position) vec4f {
    return sh_grow(su.vp * vec4f(q + offset, 1.0), nn);
}
@vertex fn vs_sh_prop_stream(@location(0) q: vec3f, @location(1) nn: vec3f,
    @location(2) m0: vec3f, @location(3) m1: vec3f, @location(4) m2: vec3f,
    @location(5) offset: vec3f, @location(6) scale: f32) -> @builtin(position) vec4f {
    let a = q * scale;
    let pos = m0 * a.x + m1 * a.y + m2 * a.z + offset;
    let nrm = m0 * nn.x + m1 * nn.y + m2 * nn.z;
    return sh_grow(su.vp * vec4f(pos, 1.0), nrm);
}
"#;

const POSE: u64 = size_of::<PoseEntry>() as u64;
const INST: u64 = size_of::<PropInst>() as u64;
const fn attr(location: u32, offset: u64) -> wgpu::VertexAttribute {
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset, shader_location: location }
}
const PLACEMENT: [wgpu::VertexAttribute; 5] = [
    attr(2, 0), attr(3, 16), attr(4, 32), attr(5, 48),
    wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32,
        offset: std::mem::offset_of!(PropInst, a) as u64, shader_location: 6 },
];

pub(super) fn pipelines(make: impl Fn(&str, &[Option<wgpu::VertexBufferLayout>]) -> wgpu::RenderPipeline) -> Pipes {
    let streams = |entry: &str, attributes: &[wgpu::VertexAttribute]| {
        make(entry, &[
            Some(wgpu::VertexBufferLayout { array_stride: POSE, step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3] }),
            Some(wgpu::VertexBufferLayout { array_stride: INST, step_mode: wgpu::VertexStepMode::Instance, attributes }),
        ])
    };
    [streams("vs_sh_actor_stream", &PLACEMENT[3..4]), streams("vs_sh_prop_stream", &PLACEMENT)]
}

#[derive(Clone, Copy)]
pub(super) struct Limits {
    slots: u64,
    poses: u64,
}

impl Limits {
    pub(super) fn new((instances, poses): Streams<'_>) -> Option<Self> {
        let vertex = wgpu::BufferUsages::VERTEX;
        (instances.usage().contains(vertex) && poses.usage().contains(vertex))
            .then(|| Self { slots: instances.size() / INST, poses: poses.size() / POSE })
    }

    // Called after the complete-slot and clip guards in Direct::slot.
    // Stay clear of sh_alpha's rounding boundary, and leave all uncertain
    // cases (including NaN) on the normal shader.
    pub(super) fn draw(self, inst: &PropInst, slot: usize, start: i32, len: usize) -> Option<(bool, i32)> {
        let actor = match inst.k[0] & 0x1ff {
            KIND_ACTOR => true,
            KIND_PROP | KIND_CAST => false,
            _ => return None,
        };
        let a = inst.a[1];
        let first = i32::try_from(inst.k[2]).ok()?;
        let end = first as u64 + len as u64;
        if !a.is_finite() || (a - (a + 0.5).floor()).abs() > 0.0625
            || slot as u64 >= self.slots || end > self.poses || end > i32::MAX as u64 {
            return None;
        }
        Some((actor, first - start))
    }
}
