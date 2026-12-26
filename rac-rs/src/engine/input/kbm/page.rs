//! [b159 CONTROLS2] What the Controls pages show, for every game and every look: a tab of options and one tab per situation the game has.
//! A pack draws the rows (its Modern and Classic pages) and calls back with what the player did. Texts: En, Fr, De, Es, It.
use super::live;
use super::names::short_name;
use super::opts::{self, Opt, OPTS};
use super::rows::{self, T5};
use super::sit::{self, Sit};
use super::types::*;
use super::Binds;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
	Options,
	Sit(Sit),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row {
	Head(&'static T5),
	Opt(Opt),
	/// An action (index into the table).
	Action(usize),
	/// Puts this tab back to the layout / the defaults.
	Reset,
}

pub const T_OPTIONS: T5 = ["Options", "Options", "Optionen", "Opciones", "Opzioni"];
pub const T_RESET: T5 = ["Reset this section", "Réinitialiser cette section", "Diesen Abschnitt zurücksetzen", "Restaurar esta sección", "Ripristina questa sezione"];
const ALSO: T5 = ["Also used by", "Aussi utilisé par", "Auch benutzt von", "También usado por", "Usato anche da"];

/// The tabs, in order. A situation that has nothing but the map and pause keys is none of the game's (R&C2 has no turret to sit in).
pub fn tabs(t: &Table) -> Vec<Tab> {
	let own = |s: &Sit| t.actions.iter().any(|a| a.sits & s.bit() != 0 && !matches!(a.output, Output::Pad(0x100 | 0x800)));
	std::iter::once(Tab::Options).chain(sit::ORDER.into_iter().filter(own).map(Tab::Sit)).collect()
}

pub fn tab_name(tab: Tab) -> &'static T5 {
	match tab {
		Tab::Options => &T_OPTIONS,
		Tab::Sit(s) => &rows::SIT_NAMES[(s as usize).min(5)],
	}
}

/// The rows of a tab; `pad` = the controller's view (only what a controller button can do, all on the tab on foot).
pub fn rows(t: &Table, tab: Tab, pad: bool) -> Vec<Row> {
	let mut v = Vec::new();
	match tab {
		Tab::Options => {
			for (g, name) in opts::GROUPS.iter().enumerate() {
				let in_g: Vec<Row> = OPTS.iter().filter(|d| d.group as usize == g && opts::available(t, d.opt)).map(|d| Row::Opt(d.opt)).collect();
				if !in_g.is_empty() {
					v.push(Row::Head(name));
					v.extend(in_g);
				}
			}
		}
		Tab::Sit(s) => {
			for (g, name) in rows::GROUPS.iter().enumerate() {
				let in_g: Vec<Row> = (0..t.actions.len().min(MAX_ACTIONS))
					.filter(|&a| t.actions[a].section as usize == g && t.actions[a].sits & s.bit() != 0 && (!pad || t.actions[a].pad_ok))
					.map(Row::Action)
					.collect();
				if !in_g.is_empty() {
					v.push(Row::Head(name));
					v.extend(in_g);
				}
			}
		}
	}
	v.push(Row::Reset);
	v
}

fn pick(t: &T5, lang: usize) -> &'static str {
	t[lang.min(4)]
}

/// The name of a row.
pub fn label(t: &Table, r: Row, lang: usize) -> &'static str {
	match r {
		Row::Head(h) => pick(h, lang),
		Row::Opt(o) => pick(&opts::def(o).label, lang),
		Row::Action(a) => t.actions.get(a).map_or("", |a| pick(&a.label, lang)),
		Row::Reset => pick(&T_RESET, lang),
	}
}

/// The value an option shows.
pub fn opt_text(o: Opt, lang: usize) -> &'static str {
	opts::def(o).values.get(opts::get(o) as usize).map_or("", |v| pick(v, lang))
}

/// The two slots of an action ("-" = empty).
pub fn slot_texts(b: &Binds, a: usize) -> [String; 2] {
	b.0.get(a).copied().unwrap_or([None; 2]).map(|i| i.map_or_else(|| "-".to_string(), short_name))
}

/// The actions that share the input of slot `slot` with `a` in a situation both work in.
pub fn conflicts(t: &Table, b: &Binds, a: usize, slot: usize) -> Vec<usize> {
	let Some(i) = b.0.get(a).and_then(|s| s[slot.min(1)]) else { return Vec::new() };
	b.shared(t, a).into_iter().filter(|&g| b.has(g, i)).collect()
}

/// "Also used by: Crouch, Map" for an action that shares a key; None when it shares none.
pub fn conflict_text(t: &Table, b: &Binds, a: usize, lang: usize) -> Option<String> {
	let v = b.shared(t, a);
	(!v.is_empty()).then(|| format!("{}: {}", pick(&ALSO, lang), v.iter().map(|&g| pick(&t.actions[g].label, lang)).collect::<Vec<_>>().join(", ")))
}

/// "Reset this section".
pub fn reset(tab: Tab) {
	match tab {
		Tab::Options => opts::reset(),
		Tab::Sit(s) => {
			let (t, l) = (live::table(), live::layout());
			let d = Binds::of(t, l);
			live::edit(|b| {
				for a in (0..t.actions.len().min(MAX_ACTIONS)).filter(|&a| t.actions[a].sits & s.bit() != 0) {
					b.0[a] = d.0[a];
				}
			});
		}
	}
}

/// What the player does on a row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
	/// Enter / a click: an action waits for a key for slot 1, an option goes one value on, Reset resets.
	Enter,
	/// An action waits for a key (or, `pad`, a controller button) for this slot.
	Capture { slot: usize, pad: bool },
	/// Empties this slot.
	Clear { slot: usize, pad: bool },
	/// Left (-1) / Right (+1) on an option.
	Step(i32),
}

/// Does it. False = refused (Pause keeps one key) or the row has no such thing; the page then says so.
pub fn act(t: &Table, tab: Tab, r: Row, what: Act) -> bool {
	use super::Cap;
	match (r, what) {
		(Row::Opt(o), Act::Enter) => opts::step(o, 1),
		(Row::Opt(o), Act::Step(d)) => opts::step(o, d),
		(Row::Action(a), Act::Enter) => live::capture_begin(Cap::Kbm(a, 0)),
		(Row::Action(a), Act::Capture { slot, pad }) => {
			if pad && !t.actions.get(a).is_some_and(|d| d.pad_ok) {
				return false;
			}
			live::capture_begin(if pad { Cap::Pad(a, slot.min(1)) } else { Cap::Kbm(a, slot.min(1)) });
		}
		(Row::Action(a), Act::Clear { slot, pad }) => return if pad { live::clear_pad(a, slot.min(1)) } else { live::clear(a, slot.min(1)) },
		(Row::Reset, Act::Enter) => reset(tab),
		_ => return false,
	}
	true
}
