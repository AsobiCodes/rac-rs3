//! Coalesce only named optional cuts.
pub(super) fn group(mode: u8) -> u8 {
    if mode != 2 || !cfg!(feature="scene-winner") { return 0; }
    let choice = crate::devtune::f32("encoder_group", 0.) as u8;
    if choice == 0 || crate::devtune::f32("body_ready", 0.) > 0.5
        || std::env::var_os("RAC_GPU_PASSES").is_some()
        || std::env::var_os("RAC_E28_TAP").is_some() { return 0; }
    choice
}

pub(super) fn joined(group:u8, name:&str)->bool {
    match group {
        1 => matches!(name, "f_pre" | "f_sky" | "f_flsh" | "f_fx" | "f_wpos" | "f_post"),
        2 => matches!(name, "f_pre" | "f_sky" | "f_flsh" | "f_fx" | "f_wpos" | "f_post" | "f_pe" | "f_sun"),
        _ => false,
    }
}

// The shadow list sometimes needs the complete water draw list to
// exclude a secondary camera. Preserve its original queue position.
impl super::Cuts {
    pub(in crate::viewer) fn hold_sun(&mut self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder) -> bool {
        if self.mode != 2 || self.group != 0 || !self.parts.is_empty() || self.mid.is_some() { return false; }
        self.cut(device, enc, "f_sun");
        self.sun_at = Some(self.parts.len());
        true
    }

    pub(in crate::viewer) fn needs_sun(&self) -> bool { self.sun_at.is_some() }

    pub(in crate::viewer) fn insert_sun(&mut self, enc: wgpu::CommandEncoder) {
        let at = self.sun_at.take().expect("pending cascades");
        let (tx, rx) = std::sync::mpsc::channel();
        super::finish_job(move || { let _ = tx.send(enc.finish()); });
        self.parts.insert(at, rx);
        if let Some((n, _)) = &mut self.mid && *n >= at { *n += 1; }
    }
}
