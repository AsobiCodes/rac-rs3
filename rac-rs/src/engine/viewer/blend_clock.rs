//! [b159 V3-1] The display clock of frame smoothing for a game that steps on its own thread: where between the last two game fields
//! this redraw is. A redraw sees a new field 0 to 1 display frame after it was made, each time a different part, so a blend that starts
//! at the redraw that first sees the field moves in uneven steps (60 fps, 50 Hz game: 0.17 to 1.0 fields a picture instead of 0.83).
//! Here the blend starts one field after the last one started, as long as that moment lies 0..1 field in the past:
//! - a field seen before its due moment, a field more than a whole field late, a long gap or a new run: the clock starts again now;
//! - a field that was itself late (a heavier scene: the last redraw WITHOUT it was already past the due moment): the blend starts at that
//!   redraw, so the clock follows and the picture does not stand still and jump at the end of every later field.
//! The start never lies after the redraw that first saw the field, so nothing is shown later than with the old start.
//! (R&C1 steps inside the redraw and blends by its accumulated frame time: even already.)

use std::time::{Duration, Instant};

/// Most fields between two seen ones that still keep the clock.
const MAX_STEP: u64 = 4;

#[derive(Default)]
pub struct BlendClock {
	/// The newest field seen and the moment its blend starts.
	field: Option<u64>,
	start: Option<Instant>,
	/// The last redraw.
	looked: Option<Instant>,
}

impl BlendClock {
	/// This redraw's place (0..1) from the field before `field` to `field`, the newest. Once per redraw; `dt` = one field in seconds.
	pub fn place(&mut self, field: u64, now: Instant, dt: f32) -> f32 {
        let diagnostics=crate::devtune::f32("phase_log",0.)>0.5;
        let elapsed=if diagnostics {self.looked.map_or(0.,|last|now.saturating_duration_since(last).as_secs_f32())}else{0.};
		if self.field != Some(field) {
			self.start = Some(self.start_of(field, now, dt));
			self.field = Some(field);
		}
		self.looked = Some(now);
		let t = self.start.map_or(dt, |s| now.saturating_duration_since(s).as_secs_f32());
        let phase=if dt > 0.0 { (t / dt).clamp(0.0, 1.0) } else { 1.0 };
        if diagnostics {eprintln!("scene phase {field} {phase:.6} {:.4}",elapsed*1000.);}
        phase
	}

	fn start_of(&self, field: u64, now: Instant, dt: f32) -> Instant {
		let one = Duration::from_secs_f32(dt.max(0.0));
		let due = match (self.field, self.start) {
			(Some(f), Some(s)) if field > f && field - f <= MAX_STEP => Some(s + one * (field - f) as u32),
			_ => None,
		};
        // Advance the actual displayed time, not an expired deadline.
        // On a repeat that reached phase 1 we have spent all available
        // motion. Discard excess time instead of predicting future poses.
        // A fresh pair carries this phase forward for short gaps only.
        if crate::devtune::f32("phase_late",0.)>=1.5
            && let (Some(d),Some(f),Some(last))=(due,self.field,self.looked)
            && last<=now && now-last < one*3 {
            let from_last=last+one*((field-f-1) as u32);
            return d.max(from_last).max(now.checked_sub(one).unwrap_or(now)).min(now);
        }
		match due {
			Some(d) if d <= now && now - d < one => self.looked.map_or(d, |l| d.max(l)),
            // A renderer close to the simulation rate can arrive barely
            // more than one step late. Resetting to zero then repeats the
            // previous pose, followed by a double step. Keep at most one
            // step of progress, never predict beyond the latest pose.
            Some(d) if d<=now && now-d<one*2 && crate::devtune::f32("phase_late",0.)>0.5 => {
                let floor=now.checked_sub(one).unwrap_or(now);
                self.looked.map_or(floor,|l|floor.max(l))
            }
			_ => now,
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The step (in fields) between shown pictures of a run at `fps`; `made(f)` = when field `f` is there (seconds).
	fn steps(fps: f64, seconds: f64, made: impl Fn(u64) -> f64) -> Vec<f64> {
		let (t0, mut c, mut f, mut last, mut out) = (Instant::now(), BlendClock::default(), 0u64, None, Vec::new());
		for k in 0..(seconds * fps) as u64 {
			let t = 0.0031 + k as f64 / fps;
			while made(f + 1) <= t {
				f += 1;
			}
			let shown = f as f64 + c.place(f, t0 + Duration::from_secs_f64(t), 0.02) as f64;
			if let Some(l) = last.replace(shown) {
				out.push(shown - l);
			}
		}
		out
	}

	#[test]
	fn an_even_frame_rate_gives_even_steps() {
		for fps in [60.0, 75.0, 100.0, 120.0, 144.0, 165.0, 170.0, 240.0] {
			let s = steps(fps, 6.0, |f| f as f64 * 0.02);
			let want = 50.0 / fps;
			for (i, d) in s.iter().enumerate().skip(s.len() / 2) {
				assert!((d - want).abs() < 2e-3, "{fps} fps, picture {i}: {d} instead of {want}");
			}
		}
	}

	/// From second 2 on every field comes 6 ms later: the clock follows and the steps are even again.
	#[test]
	fn the_clock_follows_fields_that_come_later() {
		for fps in [120.0, 144.0, 165.0, 170.0, 240.0] {
			let s = steps(fps, 8.0, |f| f as f64 * 0.02 + if f > 100 { 0.006 } else { 0.0 });
			assert!(s[s.len() / 2..].iter().all(|d| (d - 50.0 / fps).abs() < 2e-3), "{fps} fps: {:?}", &s[s.len() - 20..]);
		}
	}

	#[test]
	fn a_gap_and_a_new_run_start_again() {
		let (t0, mut c) = (Instant::now(), BlendClock::default());
		let ms = |n| t0 + Duration::from_millis(n);
		assert_eq!(c.place(10, t0, 0.02), 0.0);
		assert_eq!(c.place(10, ms(10), 0.02), 0.5);
		assert!((c.place(11, ms(25), 0.02) - 0.25).abs() < 1e-3, "due at 20 ms");
		assert!((c.place(13, ms(65), 0.02) - 0.25).abs() < 1e-3, "a skipped field keeps the clock");
		assert_eq!(c.place(40, ms(70), 0.02), 0.0, "a long gap");
		assert_eq!(c.place(3, ms(75), 0.02), 0.0, "a new run");
		assert_eq!(c.place(4, ms(140), 0.02), 0.0, "more than a field late");
	}
}
