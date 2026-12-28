//! [PC] [b20 K] Scripted keyboard for hidden test runs (a hidden window gets no keys): `RAC3_KEYS="from-to:Name+Name;..."` holds
//! the named inputs (the options file's names: `KeyW`, `Digit3`, `Tab`, `Escape`, `MouseRight`, `WheelDown`, ...) from field
//! `from` to field `to` (decimal, inclusive, counted like `RAC3_PAD`). Each field the game thread runs R&C3's own key table
//! (`kbm_table.rs`, the player's bindings) on them exactly as the window does: the Menu layer while a retail screen is frozen
//! (`menu_keys.rs`), the pad bits OR-ed on, a deflected stick replacing the window's, the weapon actions' rising edges pressed
//! (`weapon_keys.rs`). So a run proves the key -> action path field-locked. Unset = nothing (no cost).
use rac_engine::input::kbm::{self, names, Input, Wheel};

#[derive(Debug, PartialEq)]
pub struct Span {
	pub from: u64,
	pub to: u64,
	pub held: Vec<Input>,
}

/// Seconds a field (the steering ramp; PAL).
const FIELD: f32 = 0.02;

/// The rising edges of the weapon and dash bits (`kbm::pc`: 8 and up).
fn edges(bits: u32, prev: u32) -> u32 {
	bits & !prev & !0xff
}

pub struct KeyFeed {
	spans: Vec<Span>,
	prev_pc: u32,
	/// Opt-in hidden playback. Owned by this order, reset on each new feed.
	replay: Option<rac_engine::omni::InputSnap>,
	/// The wheel notches held in the last field (up, down).
	wheel: [bool; 2],
	stream: crate::input::Stream,
}

/// Parses the feed; an entry or a name that does not parse is an error (a dropped key proves nothing).
pub fn parse(s: &str) -> Result<Vec<Span>, String> {
	parse_keys(s, false)
}

fn parse_keys(s: &str, replay: bool) -> Result<Vec<Span>, String> {
	let mut v = Vec::new();
	for e in s.split(';').map(str::trim).filter(|e| !e.is_empty()) {
		let bad = |why: &str| format!("RAC3_KEYS entry '{e}': {why} (want from-to:Name+Name)");
		let (range, keys) = e.split_once(':').ok_or_else(|| bad("no ':'"))?;
		let (a, b) = range.split_once('-').unwrap_or((range, range));
		let from = a.trim().parse().map_err(|_| bad("field"))?;
		let to = b.trim().parse().map_err(|_| bad("field"))?;
		let held = keys.split('+').map(|k| {
			// F4 is a window shortcut, deliberately absent from the binding table.
			if replay && k.trim().eq_ignore_ascii_case("F4") {
				return Ok(Input::Key(winit::keyboard::KeyCode::F4));
			}
			names::from_name(k).ok_or_else(|| bad(&format!("unknown input '{k}'")))
		}).collect::<Result<Vec<_>, _>>()?;
		v.push(Span { from, to, held });
	}
	Ok(v)
}

impl KeyFeed {
	fn new(spans: Vec<Span>) -> Self {
		Self { spans, replay: None, prev_pc: 0, wheel: [false; 2], stream: crate::input::Stream::new() }
	}

	fn sample(&mut self, field: u64, menu: Option<kbm::MenuCtx>, binds: &kbm::Binds) -> kbm::Out {
		let mut held: Vec<Input> = self.spans.iter().filter(|s| (s.from..=s.to).contains(&field)).flat_map(|s| s.held.iter().copied()).collect();
		if let Some(snap) = self.replay.as_mut() {
			replay_keys(field, snap, &mut held);
		}
		let keys = held.iter().filter_map(|i| match i { Input::Key(k) => Some(*k), _ => None });
		crate::input::keyboard(&mut self.stream, FIELD, menu, keys, &|i| held.contains(&i), binds)
	}

	/// From `RAC3_KEYS` (None when unset).
	pub fn from_env() -> Result<Option<KeyFeed>, String> {
		match std::env::var("RAC3_KEYS") {
			Ok(s) => {
				let replay = std::env::var_os("RAC_TEST_WINDOW").is_some_and(|v| v == "hidden")
					&& rac_engine::devtune::f32("key_replay", 0.) > 0.5;
				let mut f = Self::new(if replay { parse_keys(&s, true)? } else { parse(&s)? });
				if replay { f.replay = Some(rac_engine::omni::InputSnap::NEUTRAL); }
				Ok(Some(f))
			}
			Err(_) => Ok(None),
		}
	}

	/// Hidden windows supply a neutral snapshot. Publish the recorded
	/// keyboard instead, except while another UI or the camera owns it.
	pub(crate) fn publish(&self) {
		if let Some(snap) = &self.replay && !rac_engine::ui::is_open() && !crate::director::flying() {
			rac_engine::omni::input::set_field(snap);
		}
	}

	/// One field: the keys held now through the table onto `pb` / `ps`; the weapon presses go to `weapon_keys`.
	pub fn field(&mut self, field: u64, frozen: bool, pb: &mut u16, ps: &mut [u8; 4]) {
		kbm::ensure_table(&crate::kbm_table::TABLE);
		let menu = crate::menu_keys::ctx(None, frozen || crate::host_screens_sub3::shown());
		self.stream.title = crate::input::title_up();
		let o = self.sample(field, menu, &kbm::binds());
		*pb |= o.buttons;
		for (k, v) in o.sticks.iter().enumerate() {
			if *v != 0x80 {
				ps[k] = *v;
			}
		}
		crate::quick_pick::note_left(true, o.sticks[2..] != [0x80; 2]);
		let prev = std::mem::replace(&mut self.prev_pc, o.pc);
		crate::input::note_dash(o.pc);
		// A notch is an event of its own, not a held key (`kbm::weapons::notch`).
		let wheel = [Wheel::Up, Wheel::Down].map(|w| self.spans.iter().any(|s| (s.from..=s.to).contains(&field) && s.held.contains(&Input::Wheel(w))));
		for (i, up) in [true, false].into_iter().enumerate() {
			if wheel[i] && !self.wheel[i] && menu.is_none() { crate::weapon_keys::notch(up); }
		}
		self.wheel = wheel;
		let fresh = edges(o.pc, prev);
		if fresh != 0 {
			eprintln!("rac3: keys: field {field}: pc actions {fresh:#x}");
			// The window polls with nothing held in between: hand over each press as an edge of its own.
			crate::weapon_keys::keys(0);
			crate::weapon_keys::keys(fresh);
			crate::weapon_keys::keys(0);
		}
		if o.buttons != 0 {
			eprintln!("rac3: keys: field {field}: pad {:#06x}", o.buttons);
		}
	}
}

/// Mirror the keyboard part of note_window_event before the game's bindings.
/// A captured key still reaches Omni, including its release, but produces no
/// game button. Mouse and wheel feeds keep their existing behaviour.
fn replay_keys(field: u64, snap: &mut rac_engine::omni::InputSnap, held: &mut Vec<Input>) {
	use rac_engine::omni::input;
	use winit::keyboard::KeyCode;
	let prev = snap.held;
	*snap = rac_engine::omni::InputSnap { focused: true, ..rac_engine::omni::InputSnap::NEUTRAL };
	let captured = crate::mods_omni::mods_running() && !rac_engine::ui::is_open()
		&& !crate::vendor_net::free() && (crate::omni_pc::modal() || input::keyboard_taken());
	for &i in held.iter() {
		let Input::Key(k) = i else { continue };
		let Some(u) = input::usage(k) else { continue };
		let (word, bit) = (usize::from(u >> 6), 1u64 << (u & 63));
		if (prev[word] | snap.held[word]) & bit == 0 {
			snap.pressed[word] |= bit;
			eprintln!("rac3: replay field {field} key {k:?} captured={captured}");
			if k == KeyCode::F4 && !captured && !rac_engine::ui::is_open() && !rac_engine::devcam::list_open() {
				crate::debug_keys::key(k);
			}
		}
		snap.held[word] |= bit;
	}
	held.retain(|i| !matches!(i, Input::Key(k) if captured || *k == KeyCode::F4));
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_engine::input::kbm::Mouse;
	use winit::keyboard::KeyCode as K;

	#[test]
	fn parses_names_and_refuses_unknown_ones() {
		let v = parse("10-20:KeyW+Digit3; 30:MouseRight+WheelDown").unwrap();
		assert_eq!(v[0], Span { from: 10, to: 20, held: vec![Input::Key(K::KeyW), Input::Key(K::Digit3)] });
		assert_eq!(v[1], Span { from: 30, to: 30, held: vec![Input::Mouse(Mouse::Right), Input::Wheel(Wheel::Down)] });
		assert!(parse("1-2:NoSuchKey").is_err());
		assert!(parse("x:KeyW").is_err());
	}

	#[test]
	fn held_escape_across_battle47p_menu_changes_waits_for_release() {
		let mut feed = KeyFeed::new(parse("270-273:Escape;365-368:Escape;370:Escape").unwrap());
		let binds = kbm::Binds::defaults(&crate::kbm_table::TABLE);
		let pause = Some(crate::menu_keys::RETAIL);
		// Start in the saved pause. Holding Esc into gameplay must not reopen it.
		assert_eq!(feed.sample(269, pause, &binds).buttons, 0);
		assert_eq!(feed.sample(270, pause, &binds).buttons, 0x10);
		assert_eq!(feed.sample(271, None, &binds).buttons, 0);
		assert_eq!(feed.sample(273, None, &binds).buttons, 0);
		assert_eq!(feed.sample(274, None, &binds).buttons, 0);
		// The observed layer switch was between fields 366 and 367.
		for field in [365, 366] {
			assert_eq!(feed.sample(field, None, &binds).buttons, 0x800);
		}
		for field in [367, 368, 369] {
			assert_eq!(feed.sample(field, pause, &binds).buttons, 0);
		}
		assert_eq!(feed.sample(370, pause, &binds).buttons, 0x10);
	}

	#[test]
	fn switching_buttons_do_not_hide_arrows_or_new_presses() {
		let mut feed = KeyFeed::new(parse("1-3:KeyW+MouseLeft+ArrowLeft;3:Enter;5:KeyW+MouseLeft").unwrap());
		let binds = kbm::Binds::defaults(&crate::kbm_table::TABLE);
		let pause = Some(crate::menu_keys::RETAIL);
		let play = feed.sample(1, None, &binds);
		assert_eq!(play.buttons, 0x8020);
		assert!(play.sticks[3] < 0x80);
		let transition = feed.sample(2, pause, &binds);
		assert_eq!(transition.buttons, 0x8000);
		assert_eq!(transition.sticks, [0x80; 4]);
		assert_eq!(feed.sample(3, pause, &binds).buttons, 0x8040);
		assert_eq!(feed.sample(4, pause, &binds).buttons, 0);
		assert_eq!(feed.sample(5, pause, &binds).buttons, 0x1040);
	}

	#[test]
	fn enter_and_esc_work_on_the_title_and_a_binding_of_the_player_wins() {
		let mut feed = KeyFeed::new(parse("1-2:Enter;4:Enter;6:Escape;8:Space;10:NumpadEnter").unwrap());
		let table = &crate::kbm_table::TABLE;
		let mut binds = kbm::Binds::defaults(table);
		assert_eq!(feed.sample(1, None, &binds).buttons & 0x70, 0, "not on the title: Start");
		feed.stream.title = true;
		assert_eq!(feed.sample(2, None, &binds).buttons, 0, "held since before the title came up");
		assert_eq!(feed.sample(3, None, &binds).buttons, 0);
		assert_eq!(feed.sample(4, None, &binds).buttons, 0x40);
		assert_eq!(feed.sample(6, None, &binds).buttons, 0x10);
		assert_eq!(feed.sample(8, None, &binds).buttons, 0x40);
		assert_eq!(feed.sample(10, None, &binds).buttons, 0x40);
		let wrench = table.actions.iter().position(|a| a.id == "wrench").unwrap();
		binds.assign(wrench, 0, Input::Key(K::Enter));
		assert_eq!(feed.sample(4, None, &binds).buttons & 0xf0, 0x80);
	}

	#[test]
	fn remaps_and_wheel_edges_stay_source_specific() {
		let mut feed = KeyFeed::new(parse("1-2:KeyN+WheelDown;4:KeyN+WheelDown").unwrap());
		let table = &crate::kbm_table::TABLE;
		let mut binds = kbm::Binds::defaults(table);
		let jump = table.actions.iter().position(|a| a.id == "jump").unwrap();
		binds.assign(jump, 0, Input::Key(K::KeyN));
		let mut live = crate::input::Stream::new();
		for field in 1..=4 {
			let recorded = feed.sample(field, None, &binds);
			let down = field != 3;
			let window = crate::input::keyboard(
				&mut live, FIELD, None, down.then_some(K::KeyN).into_iter(),
				&|i| down && matches!(i, Input::Key(K::KeyN) | Input::Wheel(Wheel::Down)),
				&binds,
			);
			assert_eq!(recorded.buttons, if down { 0x40 } else { 0 });
			assert_eq!(recorded.buttons, window.buttons);
			assert_eq!((window.pc, recorded.pc), (0, 0), "a notch is counted per event");
		}
	}
}
