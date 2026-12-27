//! The point lights read their own depth view through the moment pass.
//! Indoors they need just that layer. The level bindings still expect an array.
use super::{CASCADES, RES, SunShadow, tiles};
use crate::viewer::pipe_guard::{self, Effect};
use wgpu::{Device, Texture, TextureView, TextureViewDescriptor, TextureViewDimension};

fn depth(device: &Device, name: &str, side: u32, layers: u32) -> Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(name),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

pub(super) fn make(device: &Device, full: bool, points: bool)
    -> (Texture, [TextureView; CASCADES], TextureView, TextureView) {
    let count = CASCADES as u32 + 2;
    let scope = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let tex = depth(device, "sun shadow map", if full { RES } else { 1 }, count);
    let separate = (points && !full).then(|| depth(device, "point shadow atlas", RES, 1));
    let (tex, separate) = match pollster::block_on(scope.pop()) {
        None => (tex, separate),
        Some(e) => {
            pipe_guard::refuse(Effect::SunShadow, &e.to_string());
            (depth(device, "sun shadow fallback", 1, count), None)
        }
    };
    let layer = |k| tex.create_view(&TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2), base_array_layer: k as u32,
        array_layer_count: Some(1), ..Default::default()
    });
    let layers = std::array::from_fn(layer);
    let atlas = separate.map_or_else(|| layer(CASCADES), |t| t.create_view(&Default::default()));
    let array = tex.create_view(&TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array), ..Default::default()
    });
    (tex, layers, atlas, array)
}

impl SunShadow {
    // Grow on first use. A split pass, warp or temporary switch cannot evict
    // the other view's targets. The next level starts with empty bindings.
    pub(in crate::viewer) fn targets(&mut self, device: &Device, sun: bool, points: bool, leaving: bool) -> bool {
        if crate::devtune::f32("vram_sun", 0.) <= 0.5 || pipe_guard::off(Effect::SunShadow) { return false; }
        let full = self.tex.width() == RES;
        let atlas = self.omni.atlas.texture().width() == RES;
        if leaving {
            if !full && !atlas { return false; }
        } else if full || (!sun && (!points || atlas)) {
            return false;
        }
        let (tex, layers, atlas, array) = make(device, sun, points);
        self.omni.mom.retarget(device, &atlas);
        self.omni.atlas = atlas;
        self.roof.retarget(&tex);
        self.tiles = tiles::SunTiles::new(device, &array, tex.width(), CASCADES as u32);
        self.tex = tex;
        self.layers = layers;
        self.array = array;
        true
    }
}
