//! The vocabulary of the keyboard + mouse system: inputs, outputs, layouts and the tables a game pack hands over.

use super::sit::{Axis, AxisMap, AxisOut, Sit, Sits};
use winit::keyboard::KeyCode as K;

/// A mouse button (the five a window reports).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Mouse {
	Left,
	Right,
	Middle,
	Back,
	Forward,
}

/// A wheel notch.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Wheel {
	Up,
	Down,
}

/// One physical input a slot can hold.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Input {
	Key(K),
	Mouse(Mouse),
	Wheel(Wheel),
}

impl Input {
	/// The input as stored and matched: Numpad Enter counts as Enter (one input, either key).
	pub fn norm(self) -> Input {
		match self {
			Input::Key(K::NumpadEnter) => Input::Key(K::Enter),
			i => i,
		}
	}

	/// Whether the host's `held` says this input is down (Enter is down when either Enter key is).
	pub fn is_down(self, held: &dyn Fn(Input) -> bool) -> bool {
		match self.norm() {
			Input::Key(K::Enter) => held(Input::Key(K::Enter)) || held(Input::Key(K::NumpadEnter)),
			i => held(i),
		}
	}
}

/// What an action does when one of its inputs is down.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Output {
	/// Sets these bits of the PS2 pad word.
	Pad(u16),
	/// Moves a stick: `axis` indexes `[rx, ry, lx, ly]`, `dir` is -1 or 1 (the byte moves from 0x80 by 0x7f times it).
	Stick(u8, i8),
	/// A PC action (`pc::*`, or an id of the game pack from 24 on; bit `1 << id` of `Out::pc`).
	Pc(u8),
	/// [b159 CONTROLS2] Moves a named axis; `Table::axes` says what that is in the game.
	Axis(Axis, i8),
	/// [b159 CONTROLS2] The button the game asks for now (`Offer`).
	Interact,
}

/// [b159 CONTROLS2] The engine's PC action ids.
pub mod pc {
	/// The modern camera's aim.
	pub const AIM: u8 = 0;
	pub const ZOOM_IN: u8 = 1;
	pub const ZOOM_OUT: u8 = 2;
	/// Weapon ring cells 1..8 (`weapons.rs`).
	pub const WEAPON0: u8 = 8;
	pub const W_NEXT: u8 = 16;
	pub const W_PREV: u8 = 17;
	pub const W_LAST: u8 = 18;
	/// Dash (`steer::Dash`).
	pub const DASH: u8 = 19;
	pub const W_BITS: u32 = 0xff << WEAPON0 | 7 << W_NEXT;
}

/// [b159 CONTROLS2] Which hold / toggle option an action follows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Toggle {
	None,
	Aim,
	Crouch,
	Wheel,
	Accel,
}

/// [b159 CONTROLS2] The keyboard layouts (`kbmlayout=`): index into `ActionDef::keys`.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Layout {
	#[default]
	Modern,
	/// The keys until build 158: bound to PS2 buttons, the same in every situation.
	Classic,
	Left,
}

impl Layout {
	pub const ALL: [Layout; 3] = [Layout::Modern, Layout::Classic, Layout::Left];

	pub fn file_name(self) -> &'static str {
		["modern", "classic", "left"][self as usize]
	}

	pub fn from_name(s: &str) -> Option<Layout> {
		Layout::ALL.into_iter().find(|l| l.file_name().eq_ignore_ascii_case(s.trim()))
	}
}

/// The two keyboard + mouse slots of an action.
pub type Slots = [Option<Input>; 2];

/// One bindable action: a row of the Controls page. The standard ones are in `rows.rs`.
#[derive(Clone, Copy, Debug)]
pub struct ActionDef {
	/// Name in the options file (`kbm=`).
	pub id: &'static str,
	/// The row's name: En, Fr, De, Es, It.
	pub label: [&'static str; 5],
	/// Group of the row on its page (`rows::G_*`).
	pub section: u8,
	/// The situations the row works in.
	pub sits: Sits,
	pub output: Output,
	/// The two slots of a fresh install, per `Layout`.
	pub keys: [Slots; 3],
	pub toggle: Toggle,
	/// May not lose its last binding (Pause: the pause menu can always be opened). Applies to each device on its own.
	pub keep_one: bool,
	/// The controller may bind it (v0.5.1 pad lane): only the rows that are a PS2 button (or the Aim).
	pub pad_ok: bool,
	/// The two controller slots a fresh install has (`PadIn`: an index into `binds::PHYS`).
	pub pad_defaults: [Option<PadIn>; 2],
	/// Non-zero: the PS2 pad bit of the old controller function this action's slot 1 follows when an old `pad=` line is converted
	/// (R&C1's Aim followed "the pad's R2": 2); 0 = none.
	pub pad_follows: u16,
}

/// One controller button a slot can hold: an index into `crate::input::binds::PHYS` (0..16).
pub type PadIn = u8;

/// What a fixed menu key does (not bindable).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuOut {
	/// Only shadows the input from the game layer.
	None,
	Pad(u16),
	/// The open screen's confirm / back / alternate button (`MenuCtx`).
	Confirm,
	Back,
	Alt,
}

/// A key of the Menu layer.
#[derive(Clone, Copy, Debug)]
pub struct MenuKey {
	pub input: Input,
	pub out: MenuOut,
	/// Does nothing on a screen that takes the keys as a stick (the Galactic Map: WASD is the stick there).
	pub unless_sticks: bool,
	/// Also removed from the game layer's STICKS (Q / E: menu L1 / R1 while the sticks are on).
	pub stick_shadow: bool,
}

/// The open menu screen: its buttons and whether the keys steer a stick.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct MenuCtx {
	pub confirm: u16,
	pub back: u16,
	pub alt: u16,
	pub sticks: bool,
}

/// What a game pack hands over: the actions (their order is the page's order within a section), the Menu layer, what the named axes
/// are in the game, and the button `Interact` presses while the pack does not know what is offered.
#[derive(Clone, Copy, Debug)]
pub struct Table {
	pub actions: &'static [ActionDef],
	pub menu: &'static [MenuKey],
	pub axes: &'static [AxisMap],
	pub interact_fallback: u16,
}

/// The most actions a table may have (`Binds` is a fixed array so it stays `Copy`).
pub const MAX_ACTIONS: usize = 96;

/// The controller buttons a slot can name (`binds::PHYS`).
pub const PAD_BUTTONS: usize = 16;

impl Table {
	pub fn index(&self, id: &str) -> Option<usize> {
		self.actions.iter().position(|a| a.id.eq_ignore_ascii_case(id.trim()))
	}

	/// The first action on foot with this output (the action that drives PS2 function `output`).
	pub fn game_action(&self, output: Output) -> Option<usize> {
		self.actions.iter().position(|a| a.sits & super::sit::FOOT != 0 && a.output == output)
	}

	/// What `axis` is in situation `s`.
	pub fn axis(&self, s: Sit, axis: Axis) -> Option<AxisOut> {
		self.axes.iter().find(|m| m.sits & s.bit() != 0 && m.axis == axis).map(|m| m.out)
	}

	/// The situations that have rows.
	pub fn sits(&self) -> Sits {
		self.actions.iter().fold(0, |m, a| m | a.sits)
	}
}
