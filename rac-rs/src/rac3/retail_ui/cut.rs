//! The rest of the retail 2D UI, cut at its source: under Modern 3.0 the draw routines below put nothing into the draw list, the code that
//! calls them runs on. `sites.rs` holds the big ones (letters, icons, flat pieces, strips); these were left to the console's filter.
//! `cut_sites.rs` has their place on every story map, told by a hash of their code. They hang on the same rows as `sites.rs`, which work in
//! compiled and in interpreted code: a map's library holds only part of the game's functions, and a hook made for compiled ones alone stayed
//! silent there. F1 and the other menu styles: `active()` is false, everything is drawn as ever.
use super::cut_sites::CUTS;
use ee_oracle::cpu::Cpu;
use rac_engine::draw_gate::Row;
use rac_engine::retail_layer::census;
use std::sync::OnceLock;

/// The routines that are cut. Not yet seen, so off: icon_blend, icon_blend2, rotation, map_tile (the filter turns those away). `RAC3_UI_CUT=0`: none, they draw as before (the filter alone); `RAC3_UI_CUT=bar,arc`: only these.
const CUT: &str = "bar,sight,sight_line,arc,turned,page_strip";
fn wanted(name: &str) -> bool {
    static ON: OnceLock<Vec<String>> = OnceLock::new();
    ON.get_or_init(|| std::env::var("RAC3_UI_CUT").unwrap_or_else(|_| CUT.into()).split(',').map(|s| s.trim().to_string()).collect())
        .iter().any(|n| n == name)
}

pub(super) fn register(rows: &mut Vec<Row>) {
    rows.extend(CUTS.iter().map(|&(_, _, entry, len, hash)| Row {
        entry, len, hash, from: None, kind: "retail-layer", owned: |_, _| None, logic: None,
    }));
}

/// The sight's strip is not made in this field's list: `retail_ui::sight` holds it.
pub fn sight() -> bool {
    wanted("sight")
}

/// At the entry of a draw routine whose code is `hash`: None = none of these. Some(true) = it does nothing (all of them are void and only
/// add a packet to the draw list; "texture" is only looked at).
/// The blended icon and the turned one are the disc of the autosave and of the galaxy page, and a routine nobody calls.
pub(super) fn entry(c: &Cpu, pic: u64, hash: u64) -> Option<bool> {
    let first = CUTS.partition_point(|s| s.2 < c.pc);
    let name = CUTS[first..].iter().take_while(|s| s.2 == c.pc).find(|s| s.4 == hash)?.1;
    match name {
        "texture" => { super::sight::texture(c); return Some(false) }
        "sight" => super::sight::strip(c, pic),
        _ => (),
    }
    let cut = wanted(name);
    census::call(c, pic, name, cut);
    Some(cut)
}
