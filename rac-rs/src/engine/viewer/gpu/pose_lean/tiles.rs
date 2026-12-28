//! Ten contiguous planes per 64-thread workgroup. The final short tile
//! uses its real width so buffer size and device limits stay unchanged.
use super::MobyClass;

pub(super) fn pipe(d: &wgpu::Device) -> Option<wgpu::ComputePipeline> {
    if crate::devtune::f32("pose_tiles", 0.) <= 0.5 { return None; }
    crate::viewer::pipe_guard::optional(d, "tiled pose", || {
        let module = crate::viewer::registry::shader(d, wgpu::ShaderModuleDescriptor {
            label: Some("tiled pose"),
            source: wgpu::ShaderSource::Wgsl(include_str!("tiles.wgsl").into()),
        });
        crate::viewer::registry::compute(d, &wgpu::ComputePipelineDescriptor {
            label: Some("tiled pose"), layout: None, module: &module, entry_point: Some("bend"),
            compilation_options: Default::default(), cache: None,
        })
    })
}

pub(super) fn words(c: &MobyClass) -> Vec<u32> {
    let mut out = Vec::with_capacity(c.skin.len() * 10);
    for (tile, skin) in c.skin.chunks(64).enumerate() {
        let range = tile * 64..tile * 64 + skin.len();
        for src in [&c.mesh.positions[range.clone()], &c.normals[range]] {
            for axis in 0..3 {
                out.extend(src.iter().map(|p| p[axis].to_bits()));
            }
        }
        for k in 0..3 {
            out.extend(skin.iter().map(|s| s.weights[k].to_bits()));
        }
        out.extend(skin.iter().map(|s| {
            // Skip only trailing signed zeros. Interior zero weights,
            // out-of-range joints and all other bit patterns stay in order.
            let count = s.weights.iter().rposition(|w| w.to_bits() & 0x7fff_ffff != 0)
                .map_or(0, |k| k as u8 + 1);
            u32::from_le_bytes([s.joints[0], s.joints[1], s.joints[2], count])
        }));
    }
    out
}
