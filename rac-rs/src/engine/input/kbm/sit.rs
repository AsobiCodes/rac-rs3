//! [b159 CONTROLS2] What the player is doing (`Sit`), what the game offers him now (`Offer`) and the named axes of the vehicles.
//! The game pack says it once per game field (`set_play`, game thread); the evaluation (window thread), the prompts and the option
//! pages read it.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// A set of situations (bit = `Sit::bit`).
pub type Sits = u16;

/// What the player controls. `Menu` and `Wheel` (the weapon wheel is open) need not be reported: the menu comes with `Ctx::menu`, the
/// wheel uses the keys of `Foot`.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sit {
	#[default]
	Foot,
	/// A ground vehicle.
	Drive,
	/// A ship or glider.
	Fly,
	/// A fixed or mounted gun.
	Turret,
	/// The giant form.
	Giant,
	/// The small companion on foot.
	Clank,
	Menu,
	Wheel,
}

pub const FOOT: Sits = 1;
pub const DRIVE: Sits = 2;
pub const FLY: Sits = 4;
pub const TURRET: Sits = 8;
pub const GIANT: Sits = 16;
pub const CLANK: Sits = 32;
/// Every situation that has its own rows.
pub const ALL_PLAY: Sits = 63;
/// The situations with rows, in the order of the pages' tabs.
pub const ORDER: [Sit; 6] = [Sit::Foot, Sit::Drive, Sit::Fly, Sit::Turret, Sit::Clank, Sit::Giant];

impl Sit {
	pub const fn bit(self) -> Sits {
		match self {
			// The menu's game keys and the wheel's are the ones on foot.
			Sit::Foot | Sit::Menu | Sit::Wheel => FOOT,
			s => 1 << (s as u8),
		}
	}

	fn from_u8(v: u8) -> Sit {
		[Sit::Foot, Sit::Drive, Sit::Fly, Sit::Turret, Sit::Giant, Sit::Clank, Sit::Menu, Sit::Wheel][(v & 7) as usize]
	}
}

/// What the game offers now.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Offer {
	/// Not known on this disc: Interact presses the table's `interact_fallback`.
	#[default]
	Unknown,
	Nothing,
	/// An interaction, taken with this PS2 pad bit.
	Button(u16),
}

/// The state of play of one field.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Play {
	pub sit: Sit,
	pub offer: Offer,
	/// This vehicle has no strafe / roll: the strafe keys steer.
	pub steer_ad: bool,
}

/// A named axis; `+1` = right / faster / up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Axis {
	Steer,
	Throttle,
	Climb,
	Strafe,
	LookX,
	LookY,
}
pub const AXES: usize = 6;

/// How a game takes an axis.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AxisOut {
	/// A stick byte (`index` in `[rx, ry, lx, ly]`), `sign` = how +1 moves it, `dead` = the bytes round the centre the game ignores.
	Stick { index: u8, sign: i8, dead: u8 },
	/// The left stick of a vehicle that goes where the stick points: the axis is the sideways part, the rest points forward (so a soft
	/// turn is a small angle), unless a key moves the stick up or down itself.
	Heading { dead: u8 },
	/// Pad buttons (0 = none).
	Buttons { neg: u16, pos: u16 },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AxisMap {
	pub sits: Sits,
	pub axis: Axis,
	pub out: AxisOut,
}

fn pack(p: Play) -> u64 {
	let (k, bit) = match p.offer {
		Offer::Unknown => (0u64, 0),
		Offer::Nothing => (1, 0),
		Offer::Button(b) => (2, b as u64),
	};
	p.sit as u64 | (p.steer_ad as u64) << 8 | k << 16 | bit << 32
}

fn unpack(v: u64) -> Play {
	let offer = match v >> 16 & 3 {
		0 => Offer::Unknown,
		1 => Offer::Nothing,
		_ => Offer::Button((v >> 32) as u16),
	};
	Play { sit: Sit::from_u8(v as u8), offer, steer_ad: v >> 8 & 1 != 0 }
}

static PLAY: AtomicU64 = AtomicU64::new(0);
static GEN: AtomicU32 = AtomicU32::new(1);

/// Game thread, once per field.
pub fn set_play(p: Play) {
	let v = pack(p);
	if PLAY.swap(v, Ordering::Relaxed) != v {
		bump();
	}
}

pub fn play() -> Play {
	unpack(PLAY.load(Ordering::Relaxed))
}

/// Something a key name can depend on changed.
pub(super) fn bump() {
	GEN.fetch_add(1, Ordering::Relaxed);
}

/// A new number whenever the keys, the layout, the options, the situation or the offer changed: part of the hash of cached prompt texts.
pub fn change_gen() -> u32 {
	GEN.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_state_of_play_survives_the_word() {
		for sit in [Sit::Foot, Sit::Drive, Sit::Fly, Sit::Turret, Sit::Giant, Sit::Clank, Sit::Menu, Sit::Wheel] {
			for offer in [Offer::Unknown, Offer::Nothing, Offer::Button(0x10), Offer::Button(0x8000)] {
				let p = Play { sit, offer, steer_ad: sit == Sit::Fly };
				assert_eq!(unpack(pack(p)), p);
			}
		}
		assert_eq!(unpack(0), Play::default());
		assert_eq!(ORDER.iter().fold(0, |m, s| m | s.bit()), ALL_PLAY);
	}
}
