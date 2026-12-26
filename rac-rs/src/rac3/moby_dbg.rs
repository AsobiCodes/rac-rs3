//! Find-out switches for the native moby list (no effect unless set): `RAC3_MOBYHIDE=1bb5,a` leaves the mobies of those class
//! ids (hex) out of the native picture, `RAC3_MOBYLOG=1` prints the drawn list every 60th call.

use crate::addrs_moby as am;
use crate::scene::MobyRec;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

fn ids(v: &str) -> Vec<u16> {
	v.split(',').filter_map(|x| u16::from_str_radix(x.trim(), 16).ok()).collect()
}

fn hidden() -> &'static [u16] {
	static H: OnceLock<Vec<u16>> = OnceLock::new();
	H.get_or_init(|| std::env::var("RAC3_MOBYHIDE").map(|v| ids(&v)).unwrap_or_default())
}

/// Drops the hidden classes from `list` and logs it. Returns the units dropped: the caller keeps those native, else the overlay draws the
/// game's own packets of them over the picture.
pub fn apply(ram: &[u8], list: &mut Vec<MobyRec>) -> Vec<u32> {
	crate::fx_lights::note_domes(ram, list); // [b19 X] the blast domes for the explosion fire / light
	let (sea, h) = (rac_engine::sea_bodies::away(), hidden());
	let mut gone = Vec::new();
	if !sea.is_empty() || !h.is_empty() {
		list.retain(|m| {
			let out = am::class_id(ram, m.addr).is_some_and(|i| sea.contains(&u32::from(i)) || h.contains(&i));
			if out && !gone.contains(&m.class) { gone.push(m.class); }
			!out
		});
	}
	// [b36 WX] RAC3_MOBYLOG=N with N >= 2: every N-th call (any other value: every 60th).
	static LOG: OnceLock<u64> = OnceLock::new();
	static N: AtomicU64 = AtomicU64::new(0);
	let every = *LOG.get_or_init(|| std::env::var("RAC3_MOBYLOG").ok().map_or(0, |v| v.trim().parse::<u64>().ok().filter(|&n| n >= 2).unwrap_or(60)));
	if every > 0 && N.fetch_add(1, Ordering::Relaxed) % every == 0 {
		for m in list.iter() {
			let id = am::class_id(ram, m.addr).unwrap_or(0xffff);
			eprintln!("rac3: moby {:#x} id {id:#x} class {:#x} alpha {:#x} add {} flags {:#x} amb {:x?} light {:#x} tint {:x?} pos {:.1?} scale {:.3}", m.addr, m.class, m.alpha, m.additive, am::flags(ram, m.addr).unwrap_or(0), m.light.0, m.light.1, m.tint, m.pos, m.scale);
		}
	}
	gone
}

#[cfg(test)]
mod tests {
	#[test]
	fn ids_are_hex_and_skip_junk() {
		assert_eq!(super::ids("1bb5, a,zz,"), vec![0x1bb5, 0xa]);
	}
}
