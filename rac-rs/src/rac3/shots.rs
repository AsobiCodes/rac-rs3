//! `--shots DIR --every K`: a PNG of the emulated picture every K fields (the find-out's picture).

pub struct Shots {
	dir: String,
	every: u64,
	last: Option<u64>,
	/// [b72 W2] `RAC3_CAPTURE_REDRAWS=N`: also the native picture of up to N redraws after each saved field, until the next GS frame
	/// (0 = off). Hidden runs otherwise save only the redraw the GS frame arrives in (frame smoothing's place ~ 0).
	redraws: u32,
	/// The saved field whose following redraws are due and the next redraw number (1..).
	extra: Option<(u64, u32)>,
}

impl Shots {
	pub fn new(dir: String, every: u64) -> Result<Shots, String> {
		std::fs::create_dir_all(&dir).map_err(|e| format!("{dir}: {e}"))?;
		let redraws = std::env::var("RAC3_CAPTURE_REDRAWS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
		Ok(Shots { dir, every: every.max(1), last: None, redraws, extra: None })
	}

	/// [b72 W2] A GS frame of `field` arrived; `saved` = its picture was saved (its following redraws become due).
	pub fn arrived(&mut self, field: u64, saved: bool) {
		self.extra = (saved && self.redraws > 0).then_some((field, 1));
	}

	/// [b72 W2] The (field, redraw number) this redraw should save, if any (advances the count).
    pub fn display_step(&self,field:u64,saved:bool)->Option<u32>{
        if self.redraws!=2 || !(12..=20).contains(&field) ||
            std::env::var_os("RAC_E30_DISPLAY").is_none(){return None;}
        if saved{return Some(0);}
        self.extra.filter(|&(f,i)|f==field && i<=2).map(|(_,i)|i)
    }
    pub fn redraw_due(&mut self) -> Option<(u64, u32)> {
		let (field, i) = self.extra?;
		if i > self.redraws {
			self.extra = None;
			return None;
		}
		self.extra = Some((field, i + 1));
		Some((field, i))
	}

	/// [b72 W2] The native picture of redraw `i` after `field`: nNNNNNN_rII.png; the log line gives the blend place `t`.
	pub fn save_redraw(&self, field: u64, i: u32, t: Option<f32>, img: &rac_engine::render::Image) {
		let path = format!("{}/n{:06}_r{:02}.png", self.dir, rac_engine::serve::rel(field), i);
		match std::fs::write(&path, rac_engine::render::png(img)) {
			Ok(()) => eprintln!("rac3-play: redraw picture {path} t {t:?}"),
			Err(e) => eprintln!("rac3-play: {path}: {e}"),
		}
	}

	/// Whether the picture of `field` is due (the first picture and then every `every` fields).
	fn due(&self, field: u64) -> bool {
		match self.last {
			None => true,
			Some(l) => field >= l + self.every,
		}
	}

	/// Saves the GS picture when due; true when it did (compare mode then also saves the native picture of the same field).
	pub fn maybe_save(&mut self, field: u64, w: u32, h: u32, rgba: &[u8], schedule: Option<&rac_engine::gsfull::capture_fields::CaptureFields>) -> bool {
		if !schedule.map_or_else(|| self.due(field), |c| c.wants(field)) {
			return false;
		}
		self.last = Some(field);
		let rgb = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
		let png = rac_engine::render::png(&rac_engine::render::Image { w: w as usize, h: h as usize, rgb });
		let path = format!("{}/f{:06}.png", self.dir, rac_engine::serve::rel(field));
		match std::fs::write(&path, png) {
			Ok(()) => eprintln!("rac3-play: picture {path} ({w}x{h})"),
			Err(e) => eprintln!("rac3-play: {path}: {e}"),
		}
		true
	}

	/// The native picture of `field` (RAC3_PICTURE=compare): nNNNNNN.png beside the GS picture fNNNNNN.png.
	pub fn save_native(&self, field: u64, img: &rac_engine::render::Image) {
		let path = format!("{}/n{:06}.png", self.dir, rac_engine::serve::rel(field));
		match std::fs::write(&path, rac_engine::render::png(img)) {
			Ok(()) => eprintln!("rac3-play: native picture {path} ({}x{})", img.w, img.h),
			Err(e) => eprintln!("rac3-play: {path}: {e}"),
		}
	}

	/// A movie frame (host_movie.rs): mII_NNNNN.png (II = the run's movie number, NNNNN = its frame).
	pub fn save_movie(&self, index: u32, frame: u64, img: &rac_engine::render::Image) {
		let path = format!("{}/m{:02}_{:05}.png", self.dir, index, frame);
		match std::fs::write(&path, rac_engine::render::png(img)) {
			Ok(()) => eprintln!("rac3-play: movie picture {path} ({}x{})", img.w, img.h),
			Err(e) => eprintln!("rac3-play: {path}: {e}"),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn due_every_k_fields() {
		let mut s = Shots { dir: String::new(), every: 50, last: None, redraws: 0, extra: None };
		assert!(s.due(3));
		s.last = Some(3);
		assert!(!s.due(52));
		assert!(s.due(53));
	}
}
