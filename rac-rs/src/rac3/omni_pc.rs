//! Computed PAL script fields and the menu hand-off. Same first nine words
//! as R&C2. No RAM is mapped behind this page, including for writes.
use rac_engine::omni::{self, draw, draw_font, input};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

const BASE: u32 = 0xe4_0000;
const LEN: usize = 14 * 4;
static WANTS_BUTTON: AtomicU64 = AtomicU64::new(0);
static MODAL: AtomicU64 = AtomicU64::new(0);
static REQUEST: AtomicU32 = AtomicU32::new(0);

// One field of tolerance for the window and logic threads. A failed script
// cannot retain the menu or its button after it stops renewing the request.
fn recent(stamp: &AtomicU64) -> bool {
	let n = stamp.load(Relaxed);
	n > 0 && omni::tick_no().wrapping_sub(n) <= 1
}

pub fn modal() -> bool {
	claims() && !crate::vendor_net::free()
}

/// A running script asks for the whole screen and the input, whether or not it gets them.
pub fn claims() -> bool {
	input::capture_wanted() && recent(&MODAL) && !rac_engine::ui::is_open()
}

pub fn button() -> bool {
	recent(&WANTS_BUTTON) && !modal()
}

pub fn request(slot: u8) {
	if button() && (slot == crate::hero_tree::HERO || crate::arsenal::ALL.iter().any(|f| f.base == slot)) {
		let next = REQUEST.load(Relaxed).wrapping_add(256) & !255;
		REQUEST.store(next | u32::from(slot), Relaxed);
	}
}

/// Only a currently open weapon shop. Exclude its confirmation, armor,
/// transition frames and pages hidden under PC options.
pub fn vendor(ram: &[u8]) -> Option<crate::vendor_native::Site> {
	let site = crate::vendor_native::current()?;
	let offer = crate::modern2_vendor::current_offer(site)?;
	(!offer.armor && !offer.confirm && crate::addrs::u32_at(ram, site.base) == Some(1)).then_some(site)
}

fn cursor(ram: &[u8]) -> Option<u32> {
	let id = if let Some(site) = vendor(ram) {
		let f = crate::modern2_vendor::current_offer(site)?;
		let row = site.base + 0x140 + 20 * u32::try_from(f.sel).ok()?;
		if crate::addrs::u32_at(ram, row + 16)? & 0x00ff_0000 != 0 { return None; }
		crate::addrs::u32_at(ram, row)?
	} else {
		if !crate::pause_root::paused() { return None; }
		let f = crate::modern2_grid::facts()?;
		if f.kind != crate::modern2_grid::Kind::Weapons { return None; }
		f.cells.get(f.cur.1 * f.kind.cols() + f.cur.0)?.item
	};
	let (family, _) = crate::arsenal::record(id)?;
	let base = u32::from(family.base);
	(*ram.get((0x142ca0 + base) as usize)? != 0).then_some(base)
}

fn word(ram: &[u8], w: usize) -> u32 {
	match w {
		0 => match crate::omni_bind::mode(ram) {
			Some(crate::omni_bind::UNKNOWN_MODE) | None => 0,
			_ => crate::ammo_max::item_table(ram, omni::tick_no()).unwrap_or(0),
		},
		1 => crate::arsenal::held(ram).map_or(u32::MAX, |(f, _)| u32::from(f.base)),
		2 => {
			WANTS_BUTTON.store(omni::tick_no(), Relaxed);
			REQUEST.load(Relaxed)
		}
		3 => cursor(ram).unwrap_or(u32::MAX),
		4..=6 => draw::proportions().map_or(0., |p| p[w - 4]).to_bits(),
		7 => u32::from(draw_font::active()),
		8 if draw_font::active() => draw::view().map_or(0., |(_,_,l)| draw_font::avg_advance_game(l.scale())).to_bits(),
		9 if input::capture_wanted() && (crate::pause_root::paused() || vendor(ram).is_some()) => {
			MODAL.store(omni::tick_no(), Relaxed);
			1
		}
		10 => crate::omni_art::ready(),
		11 => crate::mod_page::pad(),
		12 => 3, // the weapon card reads omni::hud_items; from 2 on the weapon page too (`Own`), from 3 on waiting rounds, the hit and the rises
		13 => u32::from(vendor(ram).is_some()), // the shop shows its weapons: a script may put its page over it
		_ => 0,
	}
}

pub fn read(ram: &[u8], reference: u32, out: &mut [u8]) -> bool {
	let offset = reference.wrapping_sub(BASE) as usize;
	if offset >= LEN || out.is_empty() || out.len() > LEN - offset { return false; }
	let end = offset + out.len();
	let mut page = [0; LEN];
	for i in offset/4..end.div_ceil(4) {
		page[4*i..4*i+4].copy_from_slice(&word(ram, i).to_le_bytes());
	}
	out.copy_from_slice(&page[offset..end]);
	true
}

/// One snapshot per game field. Use the same on-screen rectangle as the
/// script renderer, including bars and cropped aspect ratios.
pub fn sample(hidden: bool) {
	if !crate::mods_omni::mods_running() { return; }
	let snap = if hidden || rac_engine::ui::is_open() || crate::director::flying() {
		let _ = input::take(|x,y| [x,y]);
		omni::InputSnap::NEUTRAL
	} else {
		input::take(|x,y| {
			let Some((w,h,layout)) = draw::view() else { return [x,y] };
			let [u,v] = layout.to_game(x*w, y*h);
			[u/512., v/448.]
		})
	};
	input::set_field(&snap);
}

