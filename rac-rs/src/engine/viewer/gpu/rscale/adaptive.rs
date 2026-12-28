//! One bounded DLSS input step. GPU stamps arrive several frames late.
//! Ignore stamps from before a plan change and never count one twice.
use super::{Gpu, RScale};
use crate::viewer::{passtime, targets, upscale::slot};
use std::time::{Duration, Instant};

pub(in crate::viewer) fn requested() -> bool {
	crate::devtune::f32("adaptive_dlss", 0.) == 1.
		&& slot::setting().is_some_and(|s| s.kind == slot::Kind::Dlss && (1.2..=1.7).contains(&s.ratio))
}

#[derive(Default)]
pub(super) struct Control {
	ceiling: Option<(u32, u32)>,
	last: Option<Instant>,
	since: Option<Instant>,
	count: u32,
	level: Option<usize>,
}

impl RScale {
	pub(in crate::viewer) fn dlss_ceiling(&self) -> Option<(u32, u32)> {
		self.adaptive.ceiling
	}
}

impl Control {
	fn restart(&mut self) {
		self.last = Some(Instant::now());
		self.since = None;
		self.count = 0;
	}

	fn change(&mut self, level: usize) -> bool {
		if self.level.replace(level) != Some(level) {
			self.restart();
			return self.ceiling.is_some();
		}
		let Some((at, ms)) = passtime::adaptive_span() else { return false };
		if at.elapsed() > Duration::from_secs(2) { return self.ceiling.is_some(); }
		if self.last.is_some_and(|last| at <= last) { return false; }
		let gap = self.last.replace(at).is_some_and(|last| at.duration_since(last) > Duration::from_millis(250));
		let recover = self.ceiling.is_some();
		let valid = (1.0..80.0).contains(&ms) && at.elapsed() < Duration::from_millis(500);
		let pressure = if recover { ms < 13.5 } else { ms > 17.5 };
		if gap || !valid || !pressure {
			self.since = None;
			self.count = 0;
			return false;
		}
		self.count += 1;
		let elapsed = at.duration_since(*self.since.get_or_insert(at));
		let (samples, millis) = if recover { (10, 800) } else { (5, 180) };
		self.count >= samples && elapsed >= Duration::from_millis(millis)
	}
}

impl Gpu {
	/// Before the host reads config for the camera, effects or HUD. Keep the
	/// swapchain, display size and NGX allocation stable through both steps.
	pub fn adapt_dlss_input(&mut self, playing: bool) {
		let ceiling = self.rscale.dlss_ceiling();
		let enabled = requested();
		if !enabled && ceiling.is_none() { return; }
		let active = slot::active();
		if self.rscale.planned != active || self.rscale.render != (self.config.width, self.config.height) {
			self.rscale_sync();
			return;
		}
		let base = ceiling.unwrap_or(self.rscale.render);
		let allowed = enabled && active.is_some() && base.0 >= 960 && base.1 >= 540
			&& !crate::splitview::active() && !self.screen.fg_wants();
		if !allowed || !playing {
			self.rscale.adaptive.restart();
			if allowed || ceiling.is_none() { return; }
		} else if !self.rscale.adaptive.change(self.level) {
			return;
		}
		let (w, h) = if ceiling.is_some() {
			base
		} else {
			super::render_size(base, 90, self.device.limits().max_texture_dimension_2d)
		};
		let old = self.rscale.render;
		self.presenter.flush();
		self.depth = targets::depth_view(&self.device, w, h, self.depth_format);
		self.msaa = targets::msaa_view(&self.device, self.config.format, w, h);
		self.post.reset();
		(self.config.width, self.config.height) = (w, h);
		self.rscale.render = (w, h);
		self.rscale.adaptive.ceiling = ceiling.is_none().then_some(base);
		self.rscale.adaptive.restart();
		crate::diag::note_sizes(self.real_size(), (w, h));
		eprintln!("adaptive DLSS: input {}x{} -> {w}x{h}", old.0, old.1);
	}
}
