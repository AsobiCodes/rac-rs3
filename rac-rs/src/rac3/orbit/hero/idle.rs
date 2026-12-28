//! Visible menu time only. All motion, including the lid tracks on 22
//! and 24 during both glances, comes from the disc's joint sequences.
use super::{ACTS, Act, Idle, Mood, TICKS, ra::Frame};

pub(super) fn enabled() -> bool {
	rac_engine::devtune::f32("menu_idle", 0.) > 0.5
}

#[derive(Default)]
pub(super) struct Clock {
	age: Option<f32>,
	visible: f32,
	reported: Option<(f32, Act)>,
}
impl Clock {
	pub(super) fn advance(&mut self, age: f32) -> Option<f32> {
		let Some(last) = self.age.replace(age) else { return Some(0.) };
		// Avoid racing through an idle after a hidden page or a loading stall.
		// Use a stable PAL time grid. A fixed 25 ms delay from the previous
		// upload dropped every other update when the host painted at 50 Hz.
		let previous = (self.visible * TICKS).round();
		self.visible += (age - last).clamp(0., 0.1);
		let now = (self.visible * TICKS).round();
		(now != previous).then_some(now / TICKS)
	}

	pub(super) fn report(&mut self, t: f32, act: Act) -> bool {
		if self.reported.is_some_and(|(last, a)| a == act && (0.0..0.5).contains(&(t - last))) {
			return false;
		}
		self.reported = Some((t, act));
		true
	}
}

fn order(mood: Mood) -> &'static [Act] {
	use Act::*;
	// Let each glance play through its return to neutral. The title and
	// pause root open in opposite directions and space the looks differently.
	match mood {
		Mood::Glad => &[LookLeft, Breathe, Breathe, LookRight, Breathe, LookLeft, Breathe, Breathe, Breathe, LookRight, Breathe],
		Mood::Calm => &[LookRight, Breathe, Breathe, Breathe, LookLeft, Breathe, Breathe, LookRight, Breathe, Breathe, LookLeft, Breathe],
		Mood::Weary => &[Weary],
	}
}

pub(super) fn keys(idle: &Idle, mood: Mood, t: f32, natural: bool) -> (Act, usize, f32, &Frame, &Frame) {
	let list = if natural { order(mood) } else { mood.acts() };
	// read() fills every ACTS entry in this order or rejects the whole idle.
	let clip = |act| &idle.acts[ACTS.iter().position(|v| v.0 == act).unwrap()];
	let mut left = t.max(0.);
	let ease = |u: f32| u * u * (3. - 2. * u);
	if natural {
		// The initial uploaded pose is always Breathe[0]. Ease from exactly
		// that pose, including when a low-health pause opens into sequence 73.
		let lead = if mood == Mood::Weary { 0.4 } else { 0.22 };
		if left < lead {
			return (Act::Breathe, 0, ease(left / lead), &clip(Act::Breathe).frames[0], &clip(list[0]).frames[0]);
		}
		left -= lead;
	}
	let next = |i: usize| list[(i + 1) % list.len()];
	let transition = |i: usize| natural && (list[i] != next(i) || list[i] == Act::Weary);
	let duration = |i: usize| {
		let ends = &clip(list[i]).ends;
		let end = ends[ends.len() - 1];
		if !transition(i) { return end; }
		let start = if ends.len() > 1 { ends[ends.len() - 2] } else { 0. };
		end.max(start + if list[i] == Act::Weary { 0.5 } else { 0.16 })
	};
	left %= (0..list.len()).map(duration).sum::<f32>().max(0.1);
	let mut now = 0;
	while now + 1 < list.len() && left >= duration(now) {
		left -= duration(now);
		now += 1;
	}
	let s = clip(list[now]);
	let i = s.ends.iter().position(|&end| left < end).unwrap_or(s.frames.len() - 1);
	let from = if i == 0 { 0. } else { s.ends[i - 1] };
	let seam = i + 1 == s.frames.len() && transition(now);
	let until = if seam { duration(now) } else { s.ends[i] };
	let u = ((left - from) / (until - from).max(0.001)).clamp(0., 1.);
	let b = s.frames.get(i + 1).unwrap_or_else(|| &clip(next(now)).frames[0]);
	(list[now], i, if seam { ease(u) } else { u }, &s.frames[i], b)
}
