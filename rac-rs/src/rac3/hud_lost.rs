//! RAC3_HUD_LOST=1: which visible widget groups of the game no part of the Modern HUD took over, with what is in them. One line each time
//! the visible children of such a group change. Texts of a group in this list still reach the screen as a note (`retail_ui/text.rs`).
use super::{word, Widgets};
use std::{collections::HashMap, sync::{Mutex, OnceLock}};

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("RAC3_HUD_LOST").is_ok_and(|v| v == "1"))
}

static LAST: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);

pub(super) fn log(g: &Widgets<'_>, group: u32) {
    if !on() { return; }
    let Some(line) = line(g, group) else { return };
    let mut last = super::super::locked(&LAST);
    let seen = last.get_or_insert_default();
    if seen.get(&group) != Some(&line) {
        eprintln!("hud lost: field {} map {} {line}", g.field, word(g.ram, 0x1d545c).unwrap_or(0));
        seen.insert(group, line);
    }
}

fn line(g: &Widgets<'_>, group: u32) -> Option<String> {
    super::checked(group)?;
    if !g.visible(group)? { return None; }
    let list = g.ptr(group + 44)?;
    let n = word(g.ram, list + 72)?;
    let mut s = format!("group {:x} children {n}:", g.kind(group).unwrap_or(0));
    for i in 0..n.min(18) {
        let Some(v) = g.ptr(list + 4 * i) else { continue };
        if g.visible(v) != Some(true) { continue; }
        s += &match g.class(v) {
            Some(0x1c08) => format!(" text {:?}", g.text(v).unwrap_or_default()),
            Some(0x13c8) => format!(" sprite {:x}", word(g.ram, v + 72).unwrap_or(0)),
            Some(0x3970) => format!(" graphic {:x}", word(g.ram, v + 64).unwrap_or(0)),
            Some(k) => format!(" class {k:x}"),
            None => " ?".into(),
        };
    }
    Some(s)
}
