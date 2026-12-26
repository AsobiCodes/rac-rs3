//! R3 inputs to the engine's optional frame profiler. The game loop and the
//! renderer run concurrently. Keep emulation time out of the CPU redraw total.
use rac_engine::{diag, viewer::profile};
use std::cell::RefCell;
use std::time::Instant;

thread_local! {
	static LAST: RefCell<diag::Facts> = RefCell::new(diag::Facts::default());
}

pub(crate) fn facts() -> diag::Facts {
	LAST.with(|f| f.borrow().clone())
}

fn active_camera() -> &'static str {
	if !crate::opt_rows_cam_mode::pc_follow() { "classic" }
	else if crate::opt_rows_cam_mode::springs() { "smooth" }
	else { "static" }
}

/// The engine calls the pack's facts hook on this same thread at frame_end.
pub(crate) fn finish(previous: u64, now: u64, world: Option<usize>, paused: bool, movie: bool) -> Option<Instant> {
	if diag::on() {
		let planet = world.and_then(|v| u32::try_from(v).ok()).and_then(crate::planets::get);
		LAST.with(|f| *f.borrow_mut() = diag::Facts {
			level_id: planet.map_or(-1, |p| p.level as i32),
			level: planet.map_or("", |p| p.name),
			paused,
			menu: world.is_none() && !movie,
			hero: planet.and_then(|_| crate::ground::hero()),
			camera: if movie { "movie" } else if world.is_some() { active_camera() } else { "" },
			movie,
		});
	}
	profile::frame_end(now.saturating_sub(previous).min(u32::MAX as u64) as u32);
	diag::on().then(Instant::now)
}

pub(crate) fn mark_tail(after_draw: Option<Instant>) {
	if let Some(t) = after_draw {
		diag::note_tail(t.elapsed().as_secs_f32() * 1000.0);
	}
}

pub(crate) fn game(start: Option<Instant>, frame: Instant, frame_end: Instant, send: Option<Instant>) {
	if let (Some(a), Some(b)) = (start, send) {
		let ms = |d: std::time::Duration| d.as_secs_f32() * 1000.0;
		diag::game_field(ms(frame_end - frame), ms(frame - a) + ms(b - frame_end), ms(b.elapsed()));
	}
}
