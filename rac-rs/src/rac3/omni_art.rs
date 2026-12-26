//! Publish the mod's own images, high-resolution text and cached vendor
//! previews to the existing engine draw pass. Never read a player screenshot.
use rac_engine::omni::{draw_art::{self, Art, Src}, draw_font, draw_quads};
use rac_engine::vendor_page::preview_id;
use rac_formats::level::Texture;
use std::sync::{Mutex, atomic::{AtomicU32, Ordering::Relaxed}};

pub static WEAPONS: &[(u8,&str,bool)] = &[
	(39,"shock_blaster",true),
	(47,"n60_storm",true),
	(55,"infector",true),
	(63,"annihilator",true),
	(71,"spitting_hydra",true),
	(79,"disc_blade_gun",true),
	(87,"agents_of_doom",true),
	(95,"rift_inducer",true),
	(103,"holo_shield_glove",true),
	(111,"flux_rifle",true),
	(119,"nitro_launcher",true),
	(127,"plasma_whip",true),
	(135,"suck_cannon",true),
	(143,"qwack_o_ray",true),
	(151,"ry3no",true),
	(16,"plasma_coil",true),
	(17,"lava_gun",true),
	(19,"bouncer",true),
	(21,"miniturret_glove",true),
	(22,"shield_charger",true),
];

type Classes = [Option<u16>; 20];
static MODELS: Mutex<Classes> = Mutex::new([None; 20]);
static READY: AtomicU32 = AtomicU32::new(0);

/// The bit order is the same as the pack's family table. Until an icon is
/// present, scripts can keep using text labels or their own art.
pub fn ready() -> u32 { READY.load(Relaxed) }

pub fn inventory(ram: &[u8]) {
	if !(crate::pause_root::paused() || crate::omni_pc::vendor(ram).is_some()) { return }
	let Some(t) = crate::ammo_max::item_table(ram, rac_engine::omni::tick_no()) else { return };
	let next: Classes = std::array::from_fn(|i| {
		let f = &crate::arsenal::ALL[i];
		if *ram.get(0x142ca0 + f.base as usize)? == 0 { return None }
		let r = *ram.get(0x1425c0 + f.base as usize)?;
		if r == 0 || !f.records.contains(&r) { return None }
		crate::modern2_grid::model_class(ram, t + 240 * u32::from(r))
	});
	*MODELS.lock().unwrap_or_else(|e| e.into_inner()) = next;
}

#[derive(Default)]
pub struct Upload {
	published: bool,
	last: Classes,
}

impl Upload {
	pub fn frame(&mut self, g: &mut rac_engine::viewer::Gpu) {
		if !crate::mods_omni::mods_running() { return }
		if self.published && !crate::omni_pc::modal() && !crate::omni_pc::button() { return }
		let mut available = *MODELS.lock().unwrap_or_else(|e| e.into_inner());
		crate::modern2_vendor_page::prepare(available.iter().copied().flatten());
		for entry in &mut available {
			*entry = entry.filter(|&class| rac_engine::ui::images::has(preview_id(class)));
		}
		if self.published && self.last == available { return }
		let mut textures = Vec::new();
		let mut mask = 0;
		let mut slots = [None;20];
		for (i, class) in available.into_iter().enumerate() {
			let Some((w,h,rgba)) = class.and_then(|c| crate::icons::image(preview_id(c))) else { continue };
			let (pixels, tail) = rgba.as_chunks::<4>();
			if !tail.is_empty() || (w as usize).checked_mul(h as usize) != Some(pixels.len()) { continue }
			textures.push(Texture { w: w as usize, h: h as usize, rgba: pixels.to_vec() });
			slots[i] = Some((textures.len(), w as f32, h as f32));
			mask |= 1 << i;
		}
		let icons = draw_art::defs().iter().map(|def| match def.src {
			Src::Item(id) | Src::Hud(id) => crate::arsenal::ALL.iter().position(|f| f.base == id).and_then(|i| slots[i]),
			_ => None,
		}).collect();
		let first_mod = textures.len();
		let images = draw_art::images::append(&mut textures);
		g.set_hud_art_smooth(&textures, first_mod);
		draw_art::set(Art { font: None, icons, images });
		draw_quads::set_square_text(true);
		draw_font::set_sharp_text(true);
		READY.store(mask, Relaxed);
		self.last = available;
		self.published = true;
	}
}
