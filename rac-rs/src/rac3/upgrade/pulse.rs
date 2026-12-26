//! The mode-8 weapon scene owns the lightning. This transparent accent is
//! composed on the native turntable, never sourced from the GS background.
use rac_engine::{ui::prim::{Prim, Rect, Rgba}, viewer::{Gpu, reveal}};

const RAYS: u32 = 0xce46;
const W: u32 = 512;
const H: u32 = 288;

fn radial() -> crate::icons::Img {
    let mut rgba = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            let u = (x as f32 + 0.5 - W as f32 / 2.) / H as f32;
            let v = (y as f32 + 0.5 - H as f32 / 2.) / H as f32;
            let r = u.hypot(v);
            let theta = v.atan2(u);
            let bend = (r * 21. + theta * 3.).sin() * 0.11
                + (theta * 9. - r * 55.).sin() * 0.033;
            let ray = ((theta + bend) * 3.5 + 0.5 * (theta * 2.).cos()).sin().abs();
            let rim = (-((r - 0.21) * 9.).powi(2)).exp();
            let core = (-ray * 17.).exp();
            let glow = (-ray * 3.).exp();
            let mask = ((r - 0.09) * 7.).clamp(0., 1.);
            let a = mask * (0.25 + 0.28 * rim + 0.48 * glow + 0.34 * core);
            let white = (0.12 * rim + core + glow * 0.25).min(1.);
            rgba.extend_from_slice(&[
                (118. + 137. * (rim + glow).min(1.)) as u8,
                (12. + white * 211.) as u8, (35. + white * 192.) as u8,
                (a.min(1.) * 255.) as u8,
            ]);
        }
    }
    (W, H, rgba)
}

pub(super) fn paint(g: &mut Gpu, seconds: f32) {
    // At 50 Hz the weapon enters the charge about 2.45 s into mode 8.
    let phase = (seconds - 2.4) / 0.64;
    if !(0.0..1.0).contains(&phase) { return; }
    if !rac_engine::ui::images::has(RAYS) { crate::icons::put(RAYS, radial()); }
    let flash = (phase * std::f32::consts::PI).sin().max(0.).sqrt();
    let scale = 1. + 0.14 * phase + 0.03 * (phase * 28.).sin();
    let w = 1280. * scale;
    let h = 720. * scale;
    g.ui_gpu.discard_pending_page();
    g.ui_gpu.clear_world_hud();
    g.ui_gpu.set_scene(vec![Prim::Image {
        id: RAYS, rect: Rect::new(640. - w / 2., 360. - h / 2., w, h),
        tint: Rgba::rgb(0xffffff).tint(flash), radius: 0.,
    }]);
    // Allow only the newly installed native scene over the reveal.
    reveal::cover_ui(false);
}
