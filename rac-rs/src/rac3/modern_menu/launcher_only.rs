//! [PC] Which settings have their row in the launcher and not on the game's options page
//! One line per row: a row named here leaves its tab, a section without rows goes with it. Its key,
//! default and stored value stay as they are, the presets still set it, and rows of the page may still need it (`UiMenu::unlisted`).
use rac_engine::ui::{UiRow, UiSection, UiTab};

/// Back into the game: `//` before its line.
const IDS: &[&str] = &[
	rac_engine::wfx_option::KEY, // Weapon effects; the single weapons: `hidden`
	// Graphics
	"lighting",
	// "ao",
	// "gi",
	"waves",
	rac_engine::lava_option::KEY,
	"p30haze",
	// "sunrays",
	// "fog",
	// "clouds",
	"p30stars",
	"snow",
	"furstyle",
	"p30glow",
	"dlss_preset",
	"scene_msaa",
	"renderer",
	// Display
	"picture",
	rac_engine::gsfine::choice::KEY,
	"hud",
	crate::opt_rows::KEY_SHAPE,
	"p30title",
	"p30bg",
	"p30hudtex",
	// Camera, Controls, Game, Cheats
	crate::opt_rows_camera::ID,
	"stickdz",
	"supporters",
	crate::ls_timer::KEY,
	// crate::opt_rows_p4::KEY_DEBUG,
];

pub(super) fn hidden(id: &str) -> bool {
	IDS.contains(&id) || crate::arsenal::ALL.iter().any(|f| f.key == id)
}

fn copy(r: &UiRow) -> UiRow {
	UiRow { id: r.id, kind: r.kind, label: r.label, desc: r.desc, values: r.values, def: r.def, cost: r.cost, needs: r.needs, note: r.note }
}

fn some_rows(s: &UiSection, want: bool) -> Option<UiSection> {
	let rows: Vec<UiRow> = s.rows.iter().filter(|r| hidden(r.id) == want).map(copy).collect();
	(!rows.is_empty()).then(|| UiSection { title: s.title, rows: Box::leak(rows.into_boxed_slice()) })
}

/// The tabs without the launcher's rows, and those rows.
pub(super) fn split(tabs: Vec<UiTab>) -> (&'static [UiTab], &'static [UiSection]) {
	let mut out: Vec<UiSection> = Vec::new();
	let mut left: Vec<UiTab> = Vec::new();
	for t in tabs {
		out.extend(t.sections.iter().filter_map(|s| some_rows(s, true)));
		let sections: Vec<UiSection> = t.sections.iter().filter_map(|s| some_rows(s, false)).collect();
		left.push(UiTab { id: t.id, name: t.name, sections: Box::leak(sections.into_boxed_slice()) });
	}
	(Box::leak(left.into_boxed_slice()), Box::leak(out.into_boxed_slice()))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn weapon_effects_are_on_no_tab_but_in_every_preset() {
		let m = super::super::menu();
		assert!(m.tabs.iter().flat_map(|t| t.sections).flat_map(|s| s.rows).all(|r| !hidden(r.id)));
		assert!(m.find("weaponfx").is_some() && m.find("wfx_storm").is_some());
		assert!(m.presets.iter().all(|p| p.sets.iter().any(|(id, _)| *id == "wfx_storm")));
	}
}
