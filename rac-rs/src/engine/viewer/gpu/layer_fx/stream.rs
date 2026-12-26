//! Native packet layers. A pack provides its camera and effect records.
//! The engine owns capture defaults and the lifetime of the last world draw.
use crate::gsfull::layer_tris;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Capture {
	pub surfaces: bool,
	pub effects: bool,
}

impl Default for Capture {
	fn default() -> Self {
		Self { surfaces: true, effects: true }
	}
}

impl Capture {
	/// The two names are optional per-pack diagnostic switches. A new
	/// packet-based renderer can use Capture::default().install(native).
	pub fn with_switches(surfaces: &str, effects: &str) -> Self {
		let on = |key| std::env::var_os(key).is_none_or(|v| v != "0");
		Self { surfaces: on(surfaces), effects: on(effects) }
	}

	fn for_picture(self, native: bool) -> (bool, bool) {
		let layers = native && self.surfaces;
		(layers, layers && self.effects)
	}

	pub fn install(self, native: bool) {
		let (layers, effects) = self.for_picture(native);
		layer_tris::enable(layers);
		layer_tris::enable_fx(effects);
	}
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Update<V> {
	Place { view: V, reset: bool },
	Hold,
	Clear,
}

#[derive(Default)]
pub struct Stream {
	level: Option<u32>,
	cleared: bool,
}

impl Stream {
	/// A paused scene retains its surfaces. A replacement world never
	/// inherits the previous level's glass or motion history, even when
	/// the first field of the new world is already frozen.
	pub fn update<V>(&mut self, level: u32, world: bool, frozen: bool, view: Option<V>) -> Update<V> {
		let changed = self.level.is_some_and(|last| last != level);
		self.level = Some(level);
		if world {
			if frozen && !changed {
				return Update::Hold;
			}
			if !frozen {
				if let Some(view) = view {
					self.cleared = false;
					return Update::Place { view, reset: changed };
				}
			}
		}
		if std::mem::replace(&mut self.cleared, true) { Update::Hold } else { Update::Clear }
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn new_packs_capture_glass_and_particles_together_only_in_native_mode() {
		assert_eq!(Capture::default().for_picture(true), (true, true));
		assert_eq!(Capture::default().for_picture(false), (false, false));
		assert_eq!(Capture { surfaces: false, effects: true }.for_picture(true), (false, false));
		assert_eq!(Capture { surfaces: true, effects: false }.for_picture(true), (true, false));
	}

	#[test]
	fn freeze_retains_same_world_only_and_camera_loss_clears_once() {
		use Update::*;
		let mut s = Stream::default();
		assert_eq!(s.update(2, true, false, Some(1)), Place { view: 1, reset: false });
		assert_eq!(s.update(2, true, true, None::<i32>), Hold);
		assert_eq!(s.update(3, true, true, Some(2)), Clear);
		assert_eq!(s.update(3, true, true, Some(2)), Hold);
		assert_eq!(s.update(3, true, false, Some(2)), Place { view: 2, reset: false });
		assert_eq!(s.update(4, true, false, Some(3)), Place { view: 3, reset: true });
		assert_eq!(s.update(4, true, false, None::<i32>), Clear);
		assert_eq!(s.update(4, false, false, None::<i32>), Hold);
	}
}

