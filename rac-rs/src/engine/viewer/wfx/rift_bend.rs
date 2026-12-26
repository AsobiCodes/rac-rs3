//! Lens only the resolved areas under live Rift heads. Trails and their glow
//! are already in the picture. The opaque core is emitted once, over the bend.
use super::{Card, WeaponFx, gpu, FireEnv};

#[derive(Default)]
pub(super) struct Bend {
    saved: Option<Backdrop>,
}

struct Backdrop {
    colour: wgpu::Texture,
    light: wgpu::Texture,
    bind: wgpu::BindGroup,
}

pub(in crate::viewer) struct Region {
    index: u32,
    origin: wgpu::Origin3d,
    size: wgpu::Extent3d,
}

fn head(c: &Card) -> bool {
    c.kind() == 14 && c.b[1] <= 0.5 && c.c0[3] > 0.
}

fn region(index: u32, c: &Card, m: &[[f32; 4]; 4], size: wgpu::Extent3d) -> Option<Region> {
    let [x, y, z, _] = c.p0;
    let clip = |r: usize| x*m[0][r] + y*m[1][r] + z*m[2][r] + m[3][r];
    let w = clip(3);
    if w <= 0. || clip(2) < 0. || clip(2) > w { return None; }
    // Same camera-facing axes as vs_wfx. Their lengths in the projection
    // are the norms of the first two matrix rows, including aspect.
    let axis = |r: usize, n: u32, sign: f32| {
        let half = n as f32 * 0.5;
        let centre = half * (1. + sign * clip(r) / w);
        let scale = (m[0][r].powi(2) + m[1][r].powi(2) + m[2][r].powi(2)).sqrt();
        // rf_lens radius is .206 / 3.2 of the full card. Include a gutter
        // for the secondary image, bilinear filtering and projection rounding.
        let extent = half * scale * c.m[2] * (0.206 / 3.2 * 6.25) / w + 3.;
        let lo = ((centre - extent).floor() as u32).min(n);
        let hi = ((centre + extent).ceil() as u32).min(n);
        (lo, hi.saturating_sub(lo))
    };
    let (x, width) = axis(0, size.width, 1.);
    let (y, height) = axis(1, size.height, -1.);
    (width > 0 && height > 0).then_some(Region {
        index,
        origin: wgpu::Origin3d { x, y, z: 0 },
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    })
}

/// Select after sorting and the effect budget. A culled or excess head
/// remains an ordinary card. Empty Vec does not allocate on idle frames.
pub(super) fn submit(res: &gpu::Res, pass: &mut wgpu::RenderPass<'_>, cards: &[Card],
    range: std::ops::Range<u32>, matrix: &[[f32; 4]; 4], size: Option<wgpu::Extent3d>) -> Vec<Region> {
    let mut lenses = Vec::new();
    let mut from = range.start;
    if let Some(size) = size {
        for index in range.clone() {
            let c = &cards[index as usize];
            if !head(c) { continue; }
            let Some(r) = region(index, c, matrix, size) else { continue };
            res.draw_range(pass, false, from..index);
            lenses.push(r);
            from = index + 1;
            if lenses.len() == 4 { break; }
        }
    }
    res.draw_range(pass, false, from..range.end);
    lenses
}

impl Backdrop {
    fn new(device: &wgpu::Device, res: &gpu::Res, scene: &wgpu::Texture, glow: &wgpu::Texture) -> Self {
        let make = |src: &wgpu::Texture| device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rift backdrop"), size: src.size(), mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: src.format(),
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let (colour, light) = (make(scene), make(glow));
        let c = colour.create_view(&Default::default());
        let g = light.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rift backdrop"), layout: &res.backdrop,
            entries: &[
                wgpu::BindGroupEntry { binding: 18, resource: wgpu::BindingResource::TextureView(&c) },
                wgpu::BindGroupEntry { binding: 19, resource: wgpu::BindingResource::TextureView(&g) },
            ],
        });
        Self { colour, light, bind }
    }

    fn capture(&self, enc: &mut wgpu::CommandEncoder, scene: &wgpu::Texture, glow: &wgpu::Texture, areas: &[Region]) {
        for (src, dst) in [(scene, &self.colour), (glow, &self.light)] {
            for r in areas {
                enc.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo { origin: r.origin, ..src.as_image_copy() },
                    wgpu::TexelCopyTextureInfo { origin: r.origin, ..dst.as_image_copy() }, r.size);
            }
        }
    }
}

fn attachment(view: &wgpu::TextureView) -> Option<wgpu::RenderPassColorAttachment<'_>> {
    Some(wgpu::RenderPassColorAttachment {
        view, resolve_target: None, depth_slice: None,
        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
    })
}

impl WeaponFx {
    pub(in crate::viewer) fn bend_rifts(&mut self, env: &FireEnv<'_>, enc: &mut wgpu::CommandEncoder,
        targets: (&wgpu::TextureView, &wgpu::TextureView), camera: (&wgpu::Buffer, &wgpu::TextureView), areas: &[Region]) {
        if areas.is_empty() { return; }
        // Both bindings came from res_for() earlier in this same particle pass.
        let (Some(Some(res)), Some(soft)) = (self.res.get(), env.partfx.soft_bind()) else { return };
        let (colour, light) = targets;
        let (scene, glow) = (colour.texture(), light.texture());
        let saved = &mut self.rift_bend.saved;
        if saved.as_ref().is_none_or(|b| b.colour.size() != scene.size()
            || b.colour.format() != scene.format() || b.light.format() != glow.format()) {
            *saved = Some(Backdrop::new(env.device, res, scene, glow));
        }
        let Some(back) = saved else { return };
        back.capture(enc, scene, glow, areas);
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rift light"), color_attachments: &[attachment(colour), attachment(light)],
            depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
        });
        res.set_scene(&mut pass, env.device, camera);
        pass.set_pipeline(&res.bend);
        pass.set_bind_group(1, &res.bind, &[]);
        pass.set_bind_group(2, soft, &[]);
        pass.set_bind_group(3, &back.bind, &[]);
        // All lenses read a single immutable scene. Nearby holes cannot
        // repeatedly refract one another's cores or apply glow twice.
        for r in areas {
            pass.set_scissor_rect(r.origin.x, r.origin.y, r.size.width, r.size.height);
            pass.draw(0..6, r.index..r.index + 1);
        }
        pass.set_bind_group(3, None, &[]);
        pass.set_pipeline(&res.lens);
        pass.set_scissor_rect(0, 0, scene.width(), scene.height());
        for r in areas { pass.draw(0..6, r.index..r.index + 1); }
    }
}
