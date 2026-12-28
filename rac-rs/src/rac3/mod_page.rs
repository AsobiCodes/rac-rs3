//! The page of a mod in the menu (rac_engine::ui::modpage): this game's figure, weapons and pictures for it. Shown only while a script owns
//! the menu (`omni_pc::modal`); otherwise nothing here runs.
use rac_engine::{
	ui::{
		self, modpage,
		orbit::Page,
		prim::{Prim, Rgba},
	},
	viewer::Gpu,
};

/// Its number among the menu's pages; no other page uses it.
const PAGE: u32 = 140;

/// The page itself and its texts and pictures; the shapes go to `modpage::gpu`.
pub fn scene(l: &modpage::List, suit: Option<u16>) -> (Page, Vec<Prim>) {
	let mut p = Page::new(PAGE);
	p.tilt = false;
	if let Some(m) = l.model {
		let hero = m.who == modpage::Who::Hero;
		let class = match m.who {
			modpage::Who::Hero => suit,
			modpage::Who::Class(c) => Some(c),
		};
		p.model(class, rac_engine::vendor_page::thumbnail(class));
		if !hero && rac_engine::devtune::f32("weapon_upright", 0.) > 0.5 {
			p.model_basis = class.and_then(crate::orbit::show::weapon_basis);
		}
		p.grounded = hero;
		p.still = hero;
		p.heading = m.heading;
		p.body = m.body;
		p.ring = m.ring;
	}
	let mut out: Vec<Prim> = l
		.pictures
		.iter()
		.filter_map(|v| {
			let id = rac_engine::vendor_page::thumbnail(Some(v.class))?;
			Some(Prim::Image { rect: v.rect, id, radius: 0., tint: Rgba::rgb(0xffffff).tint(v.alpha) })
		})
		.collect();
	out.extend(l.prims.iter().cloned());
	(p, out)
}

/// [P91] The game's field at which a mod's page was last really drawn.
static DRAWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn drawn() {
	DRAWN.store(rac_engine::omni::tick_no().max(1), std::sync::atomic::Ordering::Relaxed);
}

/// A mod's page stands on the screen: drawn within the last fields, not only asked for (a mod that hangs with its flag up has none).
pub fn on_screen() -> bool {
	let at = DRAWN.load(std::sync::atomic::Ordering::Relaxed);
	at > 0 && rac_engine::omni::tick_no().saturating_sub(at) <= 10
}

/// Window thread, after the menu's own pages. False = the script draws no page (its old kind of screen stays as it was).
pub fn draw(g: &mut Gpu, iso: &str) -> bool {
	let Some(l) = modpage::current().filter(|_| crate::orbit::enabled() && !ui::gpu::refused()) else {
		// Its old kind of screen, drawn by the script itself: a page on the screen as well.
		if rac_engine::omni::draw::current().is_some_and(|f| !f.cmds.is_empty()) {
			drawn();
		}
		return false;
	};
	crate::modern2_vendor_page::disc(iso);
	let hero = l.model.is_some_and(|m| m.who == modpage::Who::Hero);
	// Take one snapshot before entering the preview queue. The asset and
	// the stage must use the same suit even across a change of appearance.
	let suit = if hero { crate::orbit::suit() } else { None };
	crate::modern2_vendor_page::prepare(l.pictures.iter().map(|p| p.class).chain(l.model.and_then(|m| match m.who {
		modpage::Who::Class(c) => Some(c),
		modpage::Who::Hero => suit,
	})));
	let (page, mut prims) = scene(&l, suit);
	if prims.is_empty() {
		// The stage draws only with a scene.
		prims.push(Prim::ClipPop);
	}
	g.ui_gpu.set_scene(prims);
	g.ui_gpu.orbit.show(page);
	modpage::gpu::show(l);
	if let Some(id) = g.ui_gpu.orbit.requested()
		&& let Some(asset) = crate::modern2_vendor_page::stage_asset(id)
	{
		g.ui_gpu.orbit.supply(id, asset);
	}
	if hero {
		crate::orbit::hero::tick(g, iso, Default::default());
	}
	drawn();
	true
}

/// A script page is on the screen.
pub fn up() -> bool {
	modpage::current().is_some()
}

/// Buttons for the script: the menu's own reading (left stick = arrows), 0 while no page is up.
pub fn pad() -> u32 {
	if !up() {
		return 0;
	}
	let (buttons, sticks) = crate::modern_open::page_pad();
	u32::from(ui::input::pad_mask(ui::menu_host::pad_sample(buttons, sticks)))
}
