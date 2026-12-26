//! [b21 T] What a moby class does when its GS textures did not all arrive within scene_draw's TEX_WAIT. Before build 21 such a
//! class was built native at once with the missing textures as flat MISSING grey, and the overlay stopped drawing it (scene_draw.rs
//! `set_built`): the weapon level-up scene drew the gun as a grey silhouette. Now a class whose
//! missing textures cover a real share of its faces stays with the overlay (the PS2 picture of it, textured) until they arrive, and
//! only a class whose missing textures are a sliver of its faces goes native meanwhile: a placeholder word such as 80000004cc007ffb
//! (CT32 8x8 at TBP 0x3ffb, carried by 2-face pieces of several classes, e.g. the Veldin robot 0x18573c0 "1 of 3" in older logs)
//! must not keep a whole class off the native picture for good.

/// Missing faces may be at most 1 / MAX_SHARE of a class's textured faces for it to go native while they wait.
const MAX_SHARE: usize = 16;
/// Up to this many missing faces always go native (the 2-face placeholder pieces).
const FEW_FACES: usize = 4;

/// Should a class whose textures are still missing after the wait be built native now? `slots` = the texture slot index of each
/// textured face (FLAT faces left out), `missing[i]` = slot `i` has neither a GS texture nor an earlier build's key.
pub fn go_native(slots: impl Iterator<Item = usize>, missing: &[bool]) -> bool {
	let (mut total, mut gone) = (0usize, 0usize);
	for s in slots {
		total += 1;
		gone += usize::from(missing.get(s).copied().unwrap_or(true));
	}
	gone <= FEW_FACES || gone * MAX_SHARE <= total
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_class_mostly_without_textures_stays_with_the_overlay() {
		// The level-up gun: two small parts textured, the body's slot missing.
		let slots = (0..400).map(|f| if f < 30 { 1 } else { 0 });
		assert!(!go_native(slots, &[true, false]));
	}

	#[test]
	fn a_placeholder_word_on_a_few_faces_does_not_hold_a_class_back() {
		// A robot: 2 faces on the never-read placeholder slot 2, 600 faces textured.
		let slots = (0..602).map(|f| if f < 2 { 2 } else { f % 2 });
		assert!(go_native(slots, &[false, false, true]));
		// A big class with a small missing piece (under 1/16 of its faces).
		let slots = (0..1000).map(|f| usize::from(f < 50));
		assert!(go_native(slots, &[false, true]));
	}

	#[test]
	fn a_slot_past_the_list_counts_as_missing() {
		assert!(!go_native((0..10).map(|_| 5), &[false]));
		assert!(go_native(std::iter::empty(), &[]), "no textured faces: nothing to wait for");
	}
}
