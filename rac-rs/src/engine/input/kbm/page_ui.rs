//! [b159 CONTROLS2] The page model (`page.rs`) as rows of the engine's options screen (`ui::rows`): one Choice row picks the tab ("On foot",
//! "Vehicle", ...), the rows of the other tabs are hidden (`Needs`). The rows are made once from the pack's table; a pack puts `sections()`
//! into its Controls tab, `NEEDS_TAB` into its rules and asks `target` what a row id means.
//!
//! Row ids: `bind_tab`; `kopt_<option>`; `bind_<action>@<tab>` (a row that works in several situations is on each tab: one binding);
//! `bind_reset@<tab>`.
use super::opts::{self, Opt, OPTS};
use super::page::{self, Row, Tab};
use super::types::Table;
use super::{live, rows::T5};
use crate::ui::rows::{Cost, Needs, NeedsRule, RowKind, UiRow, UiSection};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;

pub const TAB_ROW: &str = "bind_tab";

const EMPTY: T5 = ["", "", "", "", ""];
/// No banner: the other tabs' rows are simply not there.
pub const NEEDS_TAB: NeedsRule = NeedsRule { row: TAB_ROW, set_to: 0, for_row: "", fix: None, banner: EMPTY, detail: EMPTY, button: EMPTY };

const TAB_LABEL: T5 = ["Controls for", "Commandes pour", "Steuerung für", "Controles para", "Comandi per"];
const TAB_DESC: T5 = [
	"Every situation has its own keys: the same key may do different things on foot and in a vehicle.",
	"Chaque situation a ses propres touches : une touche peut faire autre chose à pied et en véhicule.",
	"Jede Situation hat eigene Tasten: Dieselbe Taste darf zu Fuß und im Fahrzeug etwas anderes tun.",
	"Cada situación tiene sus teclas: la misma tecla puede hacer cosas distintas a pie y en un vehículo.",
	"Ogni situazione ha i suoi tasti: lo stesso tasto può fare cose diverse a piedi e in un veicolo.",
];
const BIND_DESC: T5 = [
	"Enter or click: set the first key or mouse button. Left: set the second one. Backspace: clear it. Esc cancels.",
	"Entrée ou clic : première touche ou bouton souris. Gauche : la deuxième. Retour arrière : effacer. Échap annule.",
	"Enter oder Klick: erste Taste oder Maustaste. Links: die zweite. Rücktaste: löschen. Esc bricht ab.",
	"Intro o clic: primera tecla o botón del ratón. Izquierda: la segunda. Retroceso: borrar. Esc cancela.",
	"Invio o clic: primo tasto o pulsante del mouse. Sinistra: il secondo. Backspace: cancella. Esc annulla.",
];
const RESET_DESC: T5 = [
	"Puts everything on this page back to the chosen layout.",
	"Remet toute cette page sur la disposition choisie.",
	"Setzt alles auf dieser Seite auf die gewählte Belegung zurück.",
	"Devuelve todo lo de esta página a la distribución elegida.",
	"Riporta tutto in questa pagina al layout scelto.",
];

static TAB: AtomicU8 = AtomicU8::new(0);

/// What a row id means.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
	Tab,
	Opt(Opt),
	Action(usize),
	Reset(Tab),
}

fn leak(s: String) -> &'static str {
	Box::leak(s.into_boxed_str())
}

fn row(id: &'static str, kind: RowKind, label: T5, desc: T5, values: &'static [T5], def: i32, tab: Option<usize>) -> UiRow {
	UiRow { id, kind, label, desc, values, def, cost: Cost::None, needs: tab.map(|k| Needs { row: TAB_ROW, min: k as i32, max: k as i32 }), note: None }
}

/// The Controls tab's sections for `t`.
pub fn sections(t: &'static Table) -> Vec<UiSection> {
	let tabs = page::tabs(t);
	let names: &'static [T5] = Box::leak(tabs.iter().map(|&x| *page::tab_name(x)).collect::<Vec<T5>>().into_boxed_slice());
	let pick: &'static [UiRow] = Box::leak(vec![row(TAB_ROW, RowKind::Choice, TAB_LABEL, TAB_DESC, names, 0, None)].into_boxed_slice());
	let mut out = vec![UiSection { title: ["Page", "Page", "Seite", "Página", "Pagina"], rows: pick }];
	for (k, &tab) in tabs.iter().enumerate() {
		let mut group: Option<(T5, Vec<UiRow>)> = None;
		let mut close = |g: &mut Option<(T5, Vec<UiRow>)>| {
			if let Some((title, rows)) = g.take().filter(|g| !g.1.is_empty()) {
				out.push(UiSection { title, rows: Box::leak(rows.into_boxed_slice()) });
			}
		};
		for r in page::rows(t, tab, false) {
			match r {
				Row::Head(h) => {
					close(&mut group);
					group = Some((*h, Vec::new()));
				}
				Row::Opt(o) => {
					let d = opts::def(o);
					if let Some(g) = &mut group {
						g.1.push(row(leak(format!("kopt_{}", d.id)), RowKind::Choice, d.label, d.desc, d.values, d.default as i32, Some(k)));
					}
				}
				Row::Action(a) => {
					if let Some(g) = &mut group {
						g.1.push(row(leak(format!("bind_{}@{k}", t.actions[a].id)), RowKind::Bind, t.actions[a].label, BIND_DESC, &[], 0, Some(k)));
					}
				}
				Row::Reset => {
					close(&mut group);
					group = Some((["Reset", "Réinitialiser", "Zurücksetzen", "Restaurar", "Ripristina"], vec![row(leak(format!("bind_reset@{k}")), RowKind::Bind, page::T_RESET, RESET_DESC, &[], 0, Some(k))]));
				}
			}
		}
		close(&mut group);
	}
	out
}

/// What row `id` is; None = not one of these rows.
pub fn target(id: &str) -> Option<Target> {
	if id == TAB_ROW {
		return Some(Target::Tab);
	}
	if let Some(o) = id.strip_prefix("kopt_") {
		return OPTS.iter().find(|d| d.id == o).map(|d| Target::Opt(d.opt));
	}
	let (a, k) = id.strip_prefix("bind_")?.split_once('@')?;
	let t = live::table();
	if a == "reset" {
		return page::tabs(t).get(k.parse::<usize>().ok()?).map(|&x| Target::Reset(x));
	}
	t.index(a).map(Target::Action)
}

/// The value of a tab or option row.
pub fn value(g: Target) -> i32 {
	match g {
		Target::Tab => TAB.load(Ordering::Relaxed) as i32,
		Target::Opt(o) => opts::get(o) as i32,
		_ => 0,
	}
}

pub fn set(g: Target, v: i32) {
	match g {
		Target::Tab => TAB.store(v.clamp(0, 15) as u8, Ordering::Relaxed),
		Target::Opt(o) => opts::set(o, v.clamp(0, 255) as u8),
		Target::Reset(t) if v == 1 => page::reset(t),
		_ => {}
	}
}

/// The conflict of action `a` as a row note in all languages (None = no shared key). The few texts that come up are kept.
pub fn conflict_note(a: usize) -> Option<&'static T5> {
	static SEEN: Mutex<Vec<&'static T5>> = Mutex::new(Vec::new());
	let (t, b) = (live::table(), live::binds());
	let en = page::conflict_text(t, &b, a, 0)?;
	let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
	if let Some(s) = g.iter().find(|s| s[0] == en) {
		return Some(*s);
	}
	let n: T5 = std::array::from_fn(|l| leak(page::conflict_text(t, &b, a, l).unwrap_or_default()));
	let n: &'static T5 = Box::leak(Box::new(n));
	g.push(n);
	Some(n)
}
