//! [b76 WE] PAL hits of the player's own non-explosive shots. A shot the tracker followed whose record is gone (or taken by another
//! object) on a live field ended there: its hit, or its fizzle at the end of its range. ONE point at its last place, fed `LIVE` fields:
//! the kit's Birth parts (flash, burst, ring, sparks, scorch dot) fire once, the Live core, halo and light hold for a moment. A pause,
//! a discontinuity or a level change clears the tracker first (weapon_fx.rs `begin`), so it makes no hit. Explosives keep their
//! blast rows (weapon_blasts.rs); their tracer keeps its small end spark.
use super::{WfxPoint, point, tint};
use crate::arsenal::ALL;
use rac_engine::viewer::wfx::{look_energy, rows::Look};

/// Row tags: 96 + family index (0..31 muzzles, 32..63 shots in flight, 64..95 blasts).
pub(super) const TAG: u8 = 96;
/// Fields a hit point is fed (Birth on the first, Live parts on each).
const LIVE: u8 = 3;

/// The families whose shots end in a hit, with the size of their hit against the kit's full `hit` [I sizes by the shot's look].
pub(super) fn scale(base: u8) -> Option<f32> {
	Some(match base {
		0x27 => 0.45, // Shock Blaster pellets (1862 volley)
		0x2f => 0.35, // N60 Storm rounds (1851 / 1881)
		0x37 => 0.55, // Infector goo (1e05)
		0x4f => 0.5,  // Disc Blade Gun disc (1867)
		0x5f => 0.8,  // Rift Inducer: the rift collapsing (186b)
		0x6f => 0.6,  // Flux Rifle (186f or hand-owned 0cf7)
		0x7f => 0.45, // Plasma Whip tip at the swing's end (183c)
		0x10 => 1.32, // Plasma Coil ball (0a9b, upgraded 09a9)
		_ => return None,
	})
}

/// The hit look of family `i` (tuning prefix `<family key>_hit`, e.g. `wfx_shock_hit_hit_flash`), or None.
pub(super) fn look(i: usize) -> Option<&'static Look> {
	let f = ALL.get(i)?;
	let s = scale(f.base)?;
	let name: &'static str = Box::leak(format!("r3 {} hit", f.name).into_boxed_str());
	Some(look_energy::hit_scaled(&format!("{}_hit", f.key), name, tint(f.base), s))
}

/// `RAC3_WFXLOG=1`: one stderr line per hit (find-out runs).
pub(super) fn log() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_WFXLOG").is_ok_and(|v| v.trim() != "0"))
}

#[derive(Default)]
pub(super) struct Hits {
	/// (feed id, family index, place, fields left, resolved effect tag)
	live: Vec<(u32, u8, [f32; 3], u8, u8)>,
	serial: u32,
}

impl Hits {
	pub fn clear(&mut self) {
		self.live.clear();
	}

	/// Each retired shot retains its launching family across hand changes.
	pub fn sample(&mut self, ended: &[(u8, [f32; 3], bool, u8)], out: &mut Vec<WfxPoint>) {
		for h in &mut self.live {
			h.3 = h.3.saturating_sub(1);
		}
		self.live.retain(|h| h.3 > 0);
		for &(index, pos, storm, version) in ended {
			let base = ALL[index as usize].base;
			if super::tracks::storm::family(base) { continue; } // g42
			if scale(base).is_some() && crate::weapon_options::enabled(index as usize) {
				self.serial = self.serial.wrapping_add(1);
				// Resolve once from the retired shot. A level-up or weapon change
				// during the following fields must not recolour its lingering hit.
				let tag = if base == 0x7f && super::lash::red(version) {
					super::lash::HIT
				} else if storm {
					super::STORM_HIT
				} else {
					TAG + index
				};
				self.live.push((self.serial, index, pos, LIVE, tag));
				if log() {
					eprintln!("[wfx hit] family {:#04x} id {} at {:.2?}", base, self.serial, pos);
				}
			}
		}
		for &(id, index, pos, _, tag) in &self.live {
			if crate::weapon_options::enabled(index as usize) {
				out.push(point(tag, id, pos));
			}
		}
	}
}
