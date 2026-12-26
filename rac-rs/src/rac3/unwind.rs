//! When the game thread unwinds its recompiled frames (rac2/unwind.rs, R&C1 worker/unwind.rs: the same cadence).
//!
//! Compiled guest code nests one Rust frame per retail call, and some retail paths never return through those frames, so the `ee`
//! thread's 256 MB stack fills a little every field: the all-level exe overflowed it on level 2 after ~6250 fields of random play
//! [C: run sk2_02, "thread 'ee' has overflowed its stack"; level 5 ran 17250 fields without]. Every `UNWIND_FIELDS` fields the host
//! sets `Cpu::rec_unwind` while the game thread is parked at the vblank wait; it unwinds its compiled frames there and goes on.
//! RAM is unchanged.

/// Fields between two unwinds.
const UNWIND_FIELDS: u32 = 10;

/// A due unwind that has waited this many fields runs anyway (a field loop that ends somewhere else than the vblank wait).
const UNWIND_FORCE_FIELDS: u32 = 500;

/// The unwind after field number `field` (counted after the increment): `due` = fields a due unwind has waited (0 = none),
/// `parked` = the game thread is at the vblank wait (no PC hook is inside a `Cpu::call`). Returns the new `due` and whether to
/// unwind now.
pub(crate) fn step(due: u32, field: u32, parked: bool) -> (u32, bool) {
	let due = if due > 0 {
		due.saturating_add(1)
	} else if field % UNWIND_FIELDS == 0 {
		1
	} else {
		0
	};
	if due > 0 && (parked || due > UNWIND_FORCE_FIELDS) {
		(0, true)
	} else {
		(due, false)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_tenth_field_and_only_parked() {
		assert_eq!(step(0, 9, true), (0, false));
		assert_eq!(step(0, 10, true), (0, true));
		assert_eq!(step(0, 10, false), (1, false), "not parked: the unwind waits");
		assert_eq!(step(1, 11, false), (2, false));
		assert_eq!(step(2, 12, true), (0, true), "the first parked field unwinds");
		assert_eq!(step(UNWIND_FORCE_FIELDS, 600, false), (0, true), "forced in the end");
	}
}
