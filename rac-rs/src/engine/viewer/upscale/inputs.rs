//! Only the reactive mask compares the scene on either side of the particles.
use super::{Mode, Prep, opaque_target};

pub(super) fn on_demand() -> bool {
    crate::devtune::f32("vram_reactive", 0.) > 0.5
}

impl Prep {
    pub(super) fn make_inputs(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        let size = self.render;
        if self.opaque.as_ref().is_none_or(|o| o.0 != size) {
            self.opaque = Some((size, opaque_target(device, format, size, "upscale opaque")));
        }
        if !(self.ffx_on && self.slot_on) {
            self.alpha = None;
        } else if self.alpha.as_ref().is_none_or(|a| a.0 != size) {
            self.alpha = Some((size, opaque_target(device, format, size, "upscale alpha")));
        }
    }

    // Only the main view decides. A Classic half pauses the same frame.
    pub(super) fn release_unused(&mut self, mode: Mode) {
        if on_demand() && !self.ffx_on {
            self.opaque = None;
            self.alpha = None;
            self.marks = Default::default();
        }
        // Split reprojection and frame generation also request motion inputs.
        if mode == Mode::Off && crate::devtune::f32("vram_motion", 0.) > 0.5 {
            self.gpu = None;
            self.vel = None;
            self.last = None;
            self.view = None;
        }
    }
}
