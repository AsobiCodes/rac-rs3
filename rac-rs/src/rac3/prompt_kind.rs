//! [b159 CONTROLS2] What a button glyph in a text MEANS, so its key name is the key that does it (our notes section 5).
//!
//! - An interaction prompt = a text the game's claim function looked up (interact.rs `from_claim`): its FIRST glyph is the
//!   Interact key, further glyphs ("Cross Talk / Triangle Abort") are ordinary buttons.
//! - A text that explains one vehicle names that vehicle's keys, also before the player is in it.
//! - Any other text names the keys of the situation it is shown in. Menus stay with the Menu layer (kbm_prompts.rs).
//! The kind is part of the pool entry's key, else a cached text would keep the names of another situation.
use rac_engine::input::kbm::{self, Sit};

/// Text 0x14d0 [C]: "To fly the Hovership, use the Left stick. Press Cross or L1 to ascend, ...".
const FLY_HELP: u32 = 0x14d0;
/// Text 0x186e [C]: "You can zoom in your turret view by pressing L1".
const TURRET_HELP: u32 = 0x186e;
const SITS: [Sit; 6] = [Sit::Foot, Sit::Drive, Sit::Fly, Sit::Turret, Sit::Giant, Sit::Clank];

#[derive(Clone, Copy)]
pub struct Kind {
	pub offer: bool,
	pub at: Sit,
}

impl Kind {
	/// A text with no id of its own, in the situation of now.
	pub fn plain() -> Kind {
		Kind::of(0, false, kbm::play().sit)
	}

	/// The kind of text `id`; `claimed` = the claim function asked for it.
	pub fn of(id: u32, claimed: bool, now: Sit) -> Kind {
		let at = match id { FLY_HELP => Sit::Fly, TURRET_HELP => Sit::Turret, _ => now };
		Kind { offer: claimed, at }
	}

	/// Is the glyph at byte `pos` of the text the Interact key? Only the one that opens an offered text.
	pub fn interact(self, pos: usize) -> bool {
		self.offer && pos == 0
	}

	/// Four bits for the pool entry's menu word (bits 56..60, unused by the menu's own fields).
	pub fn bits(self) -> u64 {
		let at = SITS.iter().position(|&s| s == self.at).unwrap_or(0) as u64;
		((self.offer as u64) << 3 | at) << 56
	}

	pub fn from_bits(w: u64) -> Kind {
		Kind { offer: w >> 59 & 1 == 1, at: SITS.get((w >> 56 & 7) as usize).copied().unwrap_or(Sit::Foot) }
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_the_opening_glyph_of_an_offer_is_the_interact_key() {
		let k = Kind::of(0x15f3, true, Sit::Foot);
		assert!(k.interact(0) && !k.interact(9));
		assert!(!Kind::of(0x10aa, false, Sit::Foot).interact(0), "'Triangle Exit' of a minigame is not offered by the claim function");
	}

	#[test]
	fn vehicle_help_names_the_vehicles_keys() {
		assert!(Kind::of(0x14d0, false, Sit::Foot).at == Sit::Fly);
		assert!(Kind::of(0x186e, false, Sit::Foot).at == Sit::Turret);
		assert!(Kind::of(0x132, false, Sit::Drive).at == Sit::Drive);
	}

	#[test]
	fn the_bits_come_back() {
		for at in SITS {
			for offer in [false, true] {
				let k = Kind { offer, at };
				let back = Kind::from_bits(k.bits());
				assert!(back.offer == offer && back.at == at);
				assert_eq!(k.bits() & (1 << 63 | 0x1_ffff_ffff_ffff), 0, "clear of the menu fields");
			}
		}
	}
}
