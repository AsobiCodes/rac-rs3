//! The second group of menu functions moves as a unit in some overlays.
//! Read Help's page allocator, which passes both draw and input pointers.
//! The page readers and callback installers must resolve the same base.
use crate::{modern2_help::HELP_OFF, nm3_hand, pause_root::rd};
use crate::icons::Img;
use rac_formats::level::Texture;
use std::sync::Arc;

pub fn origin(ram: &[u8], root: u32, offset: u32) -> u32 {
	if root == 0 || offset < 0x15b68 { return root; }
	let r = |a| rd(ram, a).unwrap_or_default();
	let h = root.wrapping_add(HELP_OFF + 0x10);
	if h >= 0x48 && r(h-0x48)>>16 == 0x3c05 && r(h-0x34)>>16 == 0x24a5
		&& r(h-0x40)>>16 == 0x3c07 && r(h-0x2c)>>16 == 0x24e7 && r(h-0x20)>>26 == 3
		&& nm3_hand::hi_lo(&r,h-0x48,h-0x34) == h
		&& nm3_hand::hi_lo(&r,h-0x40,h-0x2c) == h.wrapping_add(0x3a0) {
		root + 0x10
	} else {
		root
	}
}

/// Recover gp from two references to the same pause rows. Absolute addresses
/// and the data section move independently between level overlays.
pub fn pause_gp(ram: &[u8], root: u32) -> Option<u32> {
	if !(0x100000..0x2000000).contains(&root) { return None; }
	let h = root + 0x4408;
	let r = |a| rd(ram, a).unwrap_or_default();
	if r(h+0x5a4)>>16 != 0x3c02 || r(h+0x5a8)>>16 != 0x2442 || r(h+0x4e0)>>16 != 0x2791 { return None; }
	let gp = nm3_hand::hi_lo(&r,h+0x5a4,h+0x5a8).checked_sub(12)?
		.wrapping_sub(crate::nm2_pause::imm(r(h+0x4e0)));
	(0x10_8000..0x1ff_8000).contains(&gp).then_some(gp)
}

/// The lookup code references the live localization bank and record count.
/// Retaining a readable heap address across travel can select another planet's data.
pub fn bank_for_get(ram: &[u8], get: u32) -> Option<(u32,u32)> {
	let r = |a| rd(ram, a).unwrap_or_default();
	let ptr = |a| (0x10_0000..0x200_0000).contains(&a);
	if !ptr(get) || r(get+8)>>26 != 3 || r(get+0x20)>>16 != 0x3c02 || r(get+0x24)>>16 != 0x8c42 { return None; }
	let find = nm3_hand::jal_of(&r, get+8);
	if !ptr(find) || r(find)>>16 != 0x3c02 || r(find+12)>>16 != 0x2442 || r(find+16) != 0x8c43002c { return None; }
	let bank = rd(ram, nm3_hand::hi_lo(&r, get+0x20, get+0x24))?;
	let n = rd(ram, nm3_hand::hi_lo(&r, find, find+12).checked_add(44)?)?;
	if !ptr(bank) || !(1..=8192).contains(&n) || (bank+16*n) as usize > ram.len() || rd(ram,bank+8)? != u32::MAX { return None; }
	Some((bank,n))
}

pub fn text_lookup(ram: &[u8], root: u32) -> Option<u32> {
	if !(0x100000..0x2000000).contains(&root) { return None; }
	let comic = origin(ram,root,0x15b68) + 0x15b68;
	if rd(ram,comic+0x60)? != 0x240414ec || rd(ram,comic+0x68)?>>26 != 3 { return None; }
	let get = nm3_hand::jal_of(&|a|rd(ram,a).unwrap_or_default(),comic+0x68);
	(0x10_0000..0x200_0000).contains(&get).then_some(get)
}

pub fn text_bank(ram: &[u8], root: u32) -> Option<(u32,u32)> {
	bank_for_get(ram,text_lookup(ram,root)?)
}

/// The UI setter reached from the comic selector has the live stack pointer.
pub fn from_selector(ram: &[u8], comic: u32) -> Option<u32> {
	let r = |a| rd(ram, a).unwrap_or_default();
	if !(0x100000..0x2000000).contains(&comic) || r(comic+0x60) != 0x240414ec || r(comic+0xd24)>>26 != 3 { return None; }
	let set = nm3_hand::jal_of(&r, comic+0xd24);
	if r(set+4)>>16 != 0x3c02 || r(set+0x18)>>16 != 0x2444 { return None; }
	Some(nm3_hand::hi_lo(&r,set+4,set+0x18)).filter(|ui| (0x100000..0x400000).contains(ui))
}

fn addr(mem:&[u8], p:u32) -> Option<u32> {
	rd(mem,p).filter(|v| (0x100000..0x2000000).contains(v))
}

fn widget_start(ram:&[u8], ui:u32) -> Option<usize> {
	let stack = addr(ram, ui.checked_add(4)?)?;
	let depth = rd(ram, stack + 20)?;
	if depth > 4 { return None; }
	let page = addr(ram, stack + depth * 4)?;
	Some(addr(ram, page)? as usize + 0x1cc)
}

/// Only the active dictionary is valid. Other pages can still be in the allocation.
pub fn active_entries(ram:&[u8], root:u32) -> Option<&[u8]> {
	if !(0x100000..0x2000000).contains(&root) { return None; }
	let comic = origin(ram,root,0x15b68) + 0x15b68;
	let start = widget_start(ram,from_selector(ram,comic)?)?;
	let n = rd(ram,start as u32-4)? as usize;
	if n > 1024 { return None; }
	ram.get(start..start+n*8)
}

// Read the active UI page's widget table once. IDs have a page-specific
// high half, even when multiple pages use the same scene.
pub fn widgets<const N: usize>(ram: &[u8], ui: u32, prefix: u32) -> Option<[u32; N]> {
	let start = widget_start(ram,ui)?;
	let mut out = [0; N];
	for e in ram.get(start..start + 8192)?.chunks_exact(8) {
		let id = rd(e, 0)?.wrapping_sub(prefix) as usize;
		if let Some(slot) = out.get_mut(id) {
			*slot = addr(e, 4)?;
		}
	}
	Some(out)
}

/// The streamed widget and the disc preloader use the same CLUT conversion.
pub(crate) fn pif(b: &[u8]) -> Option<Arc<Img>> {
	let (w,h) = (rd(b,8)?,rd(b,12)?);
	if rd(b,0)? != 0x50494632 || rd(b,16)? != 0x13 || !(1..=1024).contains(&w)
		|| !(1..=1024).contains(&h) { return None; }
	let t = Texture::new(w as usize, h as usize, b.get(0x420..0x420+(w*h) as usize)?, b.get(32..0x420)?).ok()?;
	Some(Arc::new((w,h,t.rgba.into_flattened())))
}

#[derive(Default)]
pub struct Photo {
	key: Option<(u32, u32, u32, u32, u32)>,
	pic: Option<Arc<Img>>,
}

impl Photo {
	pub fn pic_is_set(&self) -> bool { self.pic.is_some() }
	// Shared streaming image widget. State 2 and a matching index mean
	// the loader's unpacked PIF2 is for this exact selection.
	pub fn read(&mut self, ram: &[u8], widget: u32) -> Option<Arc<Img>> {
		let ptr = |a| rd(ram,a).filter(|v| (0x100000..0x2000000).contains(v));
		if !(0x100000..0x2000000).contains(&widget) { return None; }
		let loader = ptr(widget + 0x50)?;
		let index = rd(ram, widget + 0x48)?;
		if rd(ram, loader)? != 2 || rd(ram, loader + 0x1c)?.checked_add(1)? != index { return None; }
		// Compressed streams resolve into the second buffer. For a raw
		// stream (arena challenge previews) the first buffer is the PIF2
		// itself and the second pointer is zero. A bad pointer is not raw.
		let p = if rd(ram,loader+0x10)?==0 { ptr(loader+12)? } else { ptr(loader+0x10)? };
		let (w,h) = (rd(ram,p+8)?,rd(ram,p+12)?);
		if rd(ram,p)?!=0x50494632 || rd(ram,p+16)?!=0x13 || !(1..=1024).contains(&w)
			|| !(1..=1024).contains(&h) { return None; }
		let key = (index, p, rd(ram,p+4)?,w,h);
		if self.key == Some(key) { return self.pic.clone(); }
		let img = pif(ram.get(p as usize..)?)?;
		self.key = Some(key);
		self.pic = Some(img.clone());
		Some(img)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::modern2_sp::{MOVES_OFF, SKILLS_OFF};

	#[test]
	fn both_code_pointers_must_move_and_early_pages_stay_put() {
		let root = 0x10000;
		let h = root + HELP_OFF + 16;
		let mut ram = vec![0; h as usize];
		for (back, word) in [(0x48, 0x3c050003), (0x34, 0x24a50000 | (h & 65535)), (0x40, 0x3c070003),
			(0x2c, 0x24e70000 | ((h+0x3a0) & 65535)), (0x20, 0x0c000001)] {
			ram[(h-back) as usize..(h-back+4) as usize].copy_from_slice(&word.to_le_bytes());
		}
		assert_eq!(origin(&ram, root, SKILLS_OFF), root);
		assert_eq!(origin(&ram, root, MOVES_OFF), root+16);
		ram[(h-0x2c) as usize] ^= 4;
		assert_eq!(origin(&ram, root, MOVES_OFF), root);
		assert_eq!(origin(&[], root, HELP_OFF), root);
	}

	#[test]
	fn private_overlay_when_available() {
		let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../b48/q10.ram");
		let Ok(ram) = std::fs::read(path) else { return };
		let roots = crate::pause_root::scan_sig(&ram, &crate::modern_open::CODE_RANGES);
		let root = *roots.iter().find(|r| **r == 0x46d018).unwrap();
		assert_eq!(origin(&ram, root, HELP_OFF), root+16);
		let ctl = crate::nm3_av::input_of(crate::nm3_av::Which::Ctl,root+16);
		assert!(crate::nm3_av::decode_ctl(&|a|rd(&ram,a).unwrap_or(0),ctl).is_some());
	}
}
