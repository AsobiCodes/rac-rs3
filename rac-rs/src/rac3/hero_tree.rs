//! The own entry for the player's upgrade tree beside the weapons' one: on the pause page and on the weapon page, while a script serves the
//! upgrade pages (omni_pc). H / L3 or a click; the script opens the player's tree for `HERO`, a number no weapon has.
use rac_engine::ui::{
	self,
	kit::skin2 as k,
	prim::{Prim, Rect},
};

pub const HERO: u8 = 0xff;
/// Under the status panel of the pause page.
const ROOT: Rect = Rect::new(937., 535., 297., 40.);
/// The two buttons under the model of the weapon page.
pub const WEAPON: Rect = Rect::new(400., 594., 236., 40.);
const BESIDE: Rect = Rect::new(644., 594., 236., 40.);
/// Where a click on the weapon page's button arrives: outside everything else of the page's own targets.
const TARGET: Rect = Rect::new(-600., -200., 236., 40.);

fn draw(out: &mut Vec<Prim>, r: Rect) {
	let look = crate::host_screens::look();
	let key = if look.device == ui::Device::Keyboard { "H" } else { "L3" };
	let word = ["Upgrade Ratchet", "Améliorer Ratchet", "Ratchet aufwerten", "Mejorar a Ratchet", "Potenzia Ratchet"][look.lang.min(4)];
	k::button(out, r, true, key, word);
}
pub fn root(out: &mut Vec<Prim>) {
	if crate::omni_pc::button() {
		draw(out, ROOT);
	}
}
pub fn weapons(p: &mut ui::orbit::Page, out: &mut Vec<Prim>) {
	if crate::omni_pc::button() {
		draw(out, BESIDE);
		p.map(BESIDE, TARGET);
	}
}
/// A click at a design point; true = it was for the button.
pub fn press_root(x: f32, y: f32) -> bool {
	press(ROOT, x, y)
}
pub fn press_weapons(x: f32, y: f32) -> bool {
	press(TARGET, x, y)
}
fn press(r: Rect, x: f32, y: f32) -> bool {
	let on = crate::omni_pc::button() && crate::orbit::enabled() && r.contains(x, y);
	if on {
		crate::omni_pc::request(HERO);
	}
	on
}
