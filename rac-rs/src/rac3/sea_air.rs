//! The game's bubbles in the sea outside (map 8: machines behind the windows). Pool kind 0x3c, spawned by undrawn mobies of class 6271;
//! picture 0x17, place +16, half size over 8 at +40 [I: size], alpha +7 (0 = not shown). For the engine's own sea (viewer/sea_air.rs).
use crate::native::NativeState;

const KIND: u8 = 0x3c;

/// Slot of the pool, place and size.
pub type Air = Vec<(u16, [f32; 4])>;

/// A live pool slot.
pub fn note(out: &mut Air, slot: usize, s: &[u8]) {
	if s[0] != KIND || s[7] == 0 {
		return;
	}
	let f = |at: usize| f32::from_le_bytes(s[at..at + 4].try_into().unwrap());
	let a = [f(16), f(20), f(24), f(40)];
	if a.iter().all(|v| v.is_finite()) && a[3] > 0.0 && a[3] < 1.0 {
		out.push((slot as u16, a));
	}
}

/// The bubbles of the drawn moment: between two fields they slide as everything else does (smooth.rs).
pub fn show(s: &NativeState, field: u64) {
	let at = |f: u64| s.bursts.iter().rev().find(|x| x.0 == f).map(|x| &x.1.air);
	let Some(now) = at(field) else { return };
	let last = crate::smooth::fraction().and_then(|t| Some((t, at(field.checked_sub(1)?)?)));
	let mut v: Vec<[f32; 4]> = now.iter().map(|x| x.1).collect();
	if let Some((t, last)) = last {
		// Both lists run through the pool's slots upwards.
		let mut k = 0;
		for (slot, p) in now.iter().map(|x| x.0).zip(&mut v) {
			while last.get(k).is_some_and(|l| l.0 < slot) {
				k += 1;
			}
			if let Some((_, l)) = last.get(k).filter(|l| l.0 == slot && (0..3).all(|i| (l.1[i] - p[i]).abs() < 0.6)) {
				*p = std::array::from_fn(|i| l[i] + (p[i] - l[i]) * t);
			}
		}
	}
	rac_engine::viewer::sea_air::set(v);
}
