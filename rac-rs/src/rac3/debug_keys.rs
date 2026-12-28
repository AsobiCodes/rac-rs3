//! [PC] [b29 D] R&C1's debug keys for R&C3, behind the Debug mode row (Off = nothing registered, nothing written). Keys (not used by
//! the game or the window: grep of host.rs / engine, F6 = achievements list in the pause menu, F9 / F5 = quick load / save, F11 = full screen):
//! F3 +10000 bolts
//! (cap 9999999), F4 hide HUD (gameplay only), PageUp / PageDown warp to the next / previous planet, F10 split view PS2 / ours (split_view.rs; [ ] Home move the divider, Shift + F10 the labels) (p4.rs; the target shows in the title).
//! Any press latches the achievements cheat flag (`ach.rs` also latches while the row is On). The window thread records presses
//! (atomics); the game thread applies them after a field (`field`, called by p4.rs).
//! RAM [C]: health 0x1a7430 (set to the max word by the retail reset 0x3b2770, compared `health < max` at 0x3792c8), max health
//! (nanotech) 0x142668, bolts i32 0x142660, ammo u32 0x1427f0 + 4 * item (max = u16 +0x8a of the item's current record, modern2_grid).
//! Test feed: `RAC3_DEBUGKEYS_FEED=FIELD:LETTERS;...` (g god, a ammo, b bolts, h hide HUD, w warp +1, HN health = N, lN ammo = N, x the weapon in hand is due for its next level).
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use winit::keyboard::KeyCode;

pub(crate) const HEALTH: usize = 0x1a_7430;
pub(crate) const MAX_HEALTH: usize = 0x14_2668;
const BOLTS: usize = 0x14_2660;
const AMMO: usize = 0x14_27f0;
const BOLT_ADD: i32 = 10_000;
const BOLT_CAP: i32 = 9_999_999;
const P_GOD: u32 = 1;
const P_AMMO: u32 = 2;
const P_BOLTS: u32 = 4;
const P_HIDE: u32 = 8;
// Window already applied F4. The next field still records debug use.
const P_HIDE_APPLIED: u32 = 16;
/// Test feed only: the weapon in hand gets the experience its next level needs.
const P_LEVEL: u32 = 1 << 16;

static PENDING: AtomicU32 = AtomicU32::new(0);
static HIDE: AtomicBool = AtomicBool::new(false);

struct St {
	god: bool,
	ammo: bool,
	note: Option<(String, Instant)>,
}

static ST: Mutex<St> = Mutex::new(St { god: false, ammo: false, note: None });

fn on() -> bool {
	std::env::var_os("RAC3_DEBUG").is_some() || crate::opt_rows_p4::debug_on(&crate::options::get())
}

fn st() -> std::sync::MutexGuard<'static, St> {
	ST.lock().unwrap_or_else(|e| e.into_inner())
}

/// Window thread: a key press. True = taken (Debug mode On and one of the keys).
pub(crate) fn key(k: KeyCode) -> bool {
	let bit = match k {
		KeyCode::F3 => P_BOLTS,
		KeyCode::F4 => P_HIDE,
		_ => return false,
	};
	if !on() {
		return false;
	}
	if bit == P_HIDE && clean_f4() {
		// In a frozen scene there may be no next field until P is pressed.
		let h = !HIDE.fetch_xor(true, Ordering::Relaxed);
		eprintln!("rac3-debug: hide HUD {h}");
		PENDING.fetch_or(P_HIDE_APPLIED, Ordering::SeqCst);
	} else {
		PENDING.fetch_or(bit, Ordering::SeqCst);
	}
	true
}

/// A note for the title for a few seconds (the warp target, "GOD ON", ...).
pub(crate) fn note(s: &str) {
	eprintln!("rac3-debug: {s}");
	st().note = Some((s.to_string(), Instant::now()));
}

/// Appended to the window title: the switches that are on and the last event.
pub fn title_suffix() -> String {
	if !on() {
		return String::new();
	}
	let s = st();
	let mut t = String::new();
	for (f, n) in [(s.god, "GOD ON"), (s.ammo, "AMMO ON"), (HIDE.load(Ordering::Relaxed), "HUD HIDDEN")] {
		if f {
			t += &format!(" - {n}");
		}
	}
	if let Some((n, at)) = &s.note {
		if at.elapsed() < Duration::from_secs(3) {
			t += &format!(" - {n}");
		}
	}
	t
}

/// The HUD is hidden (Debug mode On, F4): the render thread strips the HUD quads in gameplay.
pub fn hidden() -> bool {
	HIDE.load(Ordering::Relaxed) && on()
}

fn clean_f4() -> bool {
	rac_engine::devtune::f32("clean_f4", 0.) > 0.5
}

/// Suppress debug text without toggling the separate Shift+F10 preference.
pub(crate) fn hide_debug_text() -> bool {
	hidden() && clean_f4()
}

pub(crate) fn rd(ram: &[u8], a: usize) -> i32 {
	ram.get(a..a + 4).map_or(0, |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub(crate) fn wr(ram: &mut [u8], a: usize, v: i32) {
	if let Some(b) = ram.get_mut(a..a + 4) {
		b.copy_from_slice(&v.to_le_bytes());
	}
}

fn feed(field: u64) -> (u32, Option<i32>, Option<i32>, bool) {
	std::env::var("RAC3_DEBUGKEYS_FEED").map_or((0, None, None, false), |v| parse_feed(&v, field))
}

fn parse_feed(v: &str, field: u64) -> (u32, Option<i32>, Option<i32>, bool) {
	let (mut bits, mut hp, mut ammo, mut warp) = (0, None, None, false);
	for part in v.split([';', ',']) {
		let Some((f, keys)) = part.split_once(':') else { continue };
		if f.trim().parse() != Ok(field) {
			continue;
		}
		let mut it = keys.trim().chars().peekable();
		while let Some(c) = it.next() {
			let mut n = String::new();
			while let Some(d) = it.next_if(|d| d.is_ascii_digit()) {
				n.push(d);
			}
			match c {
				'g' => bits |= P_GOD,
				'a' => bits |= P_AMMO,
				'b' => bits |= P_BOLTS,
				'h' => bits |= P_HIDE,
				'x' => bits |= P_LEVEL,
				'w' => warp = true,
				'H' => hp = n.parse().ok(),
				'l' => ammo = n.parse().ok(),
				_ => {}
			}
		}
	}
	(bits, hp, ammo, warp)
}

/// Game thread, after a field. Returns true when the feed asks for a warp.
pub(crate) fn field(ram: &mut [u8], field: u64) -> bool {
	if !on() {
		{
			let mut s = st();
			(s.god, s.ammo, s.note) = (false, false, None);
		}
		HIDE.store(false, Ordering::Relaxed);
		PENDING.store(0, Ordering::SeqCst);
		return false;
	}
	let (fbits, fhp, fammo, fwarp) = feed(field);
	let bits = PENDING.swap(0, Ordering::SeqCst) | fbits;
	let mut s = st();
	if bits != 0 {
		// Any debug use latches the achievements cheat flag for good.
		rac_engine::achievements::note_cheats_why(true, false, rac_engine::achievements::CheatCause::Debug);
	}
	if bits & P_GOD != 0 {
		s.god = !s.god;
		s.note = Some((format!("GOD {}", if s.god { "ON" } else { "OFF" }), Instant::now()));
		eprintln!("rac3-debug: god {}", s.god);
	}
	if bits & P_AMMO != 0 {
		s.ammo = !s.ammo;
		s.note = Some((format!("AMMO {}", if s.ammo { "ON" } else { "OFF" }), Instant::now()));
		eprintln!("rac3-debug: infinite ammo {}", s.ammo);
	}
	if bits & P_HIDE != 0 {
		let h = !HIDE.fetch_xor(true, Ordering::Relaxed);
		eprintln!("rac3-debug: hide HUD {h}");
	}
	if bits & P_BOLTS != 0 {
		let b = rd(ram, BOLTS).max(0).saturating_add(BOLT_ADD).min(BOLT_CAP);
		wr(ram, BOLTS, b);
		s.note = Some(("+10000 BOLTS".into(), Instant::now()));
		eprintln!("rac3-debug: +10000 bolts -> {b}");
	}
	if bits & P_LEVEL != 0 {
		crate::upgrade::due_now(ram);
	}
	let max = rd(ram, MAX_HEALTH);
	if s.god && (1..=100).contains(&max) {
		let hp = rd(ram, HEALTH);
		if hp > 0 && hp < max {
			eprintln!("rac3-debug: god: health {hp} -> {max} at field {field}");
			wr(ram, HEALTH, max);
		}
	}
	if s.ammo {
		crate::ammo_max::top_up(ram, field, true);
	}
	// Test pokes, after the top-up: the next field's top-up shows.
	if let Some(h) = fhp {
		wr(ram, HEALTH, h);
	}
	if let Some(l) = fammo {
		for c in crate::ammo_max::capacities(ram, field) {
			wr(ram, AMMO + 4 * c.0 as usize, l);
		}
	}
	fwarp
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn rd_wr_round_trip_and_bounds() {
		let mut r = vec![0u8; 8];
		wr(&mut r, 4, -5);
		assert_eq!(rd(&r, 4), -5);
		wr(&mut r, 6, 9);
		assert_eq!(rd(&r, 6), 0, "out of range reads 0, writes nothing");
		assert_eq!(r[..4], [0; 4]);
	}

	#[test]
	fn the_feed_parses_letters_and_numbers() {
		const V: &str = "5:gab;7:H3l2w;9:h";
		assert_eq!(parse_feed(V, 5), (P_GOD | P_AMMO | P_BOLTS, None, None, false));
		assert_eq!(parse_feed(V, 7), (0, Some(3), Some(2), true));
		assert_eq!(parse_feed(V, 9), (P_HIDE, None, None, false));
		assert_eq!(parse_feed(V, 8), (0, None, None, false));
	}

	#[test]
	fn keys_are_taken_only_for_the_debug_keys() {
		assert!(!key(KeyCode::KeyA));
		assert!(!key(KeyCode::F10));
	}
}
