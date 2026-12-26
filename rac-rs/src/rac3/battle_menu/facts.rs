//! PAL battleprobe46.ram. The page already resolves the mission list, unlocks, language,
//! prize (including challenge-mode multipliers) and selected picture. Read these from
//! the backing objects of the game's page, independent of any PS2 framebuffer.
use super::{addr, rd, Site};
use crate::icons::Img;
pub use crate::menu_sites::Photo;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Row {
	pub name: String,
	pub done: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Facts {
	pub galaxy: Option<super::galaxy::Chart>,
	pub title: String,
	pub select: String,
	pub vendor: String,
	pub operation: String,
	pub part: String,
	pub brief: String,
	pub prize: String,
	pub amount: String,
	pub rows: Vec<Row>,
	pub selected: usize,
	pub picture: Option<Arc<Img>>,
}

pub(super) fn text(ram: &[u8], p: u32, cap: usize) -> Option<String> {
	let b = ram.get(p as usize..)?;
	let b = &b[..b.len().min(cap)];
	let raw = b.get(..b.iter().position(|&x| x == 0)?)?;
	Some(crate::l10n::text(raw).trim().to_owned())
}

pub fn read(ram: &[u8], s: Site, cache: &mut Photo) -> Option<Facts> {
	let list = s.list;
	let n = rd(ram, list + 12)?;
	let selected = rd(ram, list + 4)?.checked_add(rd(ram, list + 8)?)?;
	let limit = if s.planets.is_some() {30} else {20};
	if !(1..=limit).contains(&n) || selected >= n || rd(ram, list + 20)? != 1 { return None; }
	let entries = addr(ram, list + 0xb0)?;
	let mut rows = Vec::new();
	for i in 0..n {
		let p = entries + i * 0x44;
		let name = text(ram, p, 64)?;
		if name.is_empty() { return None; }
		rows.push(Row { name, done: rd(ram, p + 64)? & 4 != 0 });
	}
	if let Some(planets) = s.planets {
		return super::galaxy::read(ram,s,planets,rows,selected as usize,cache);
	}
	let nodes = crate::menu_sites::widgets::<24>(ram, s.ui, 0x1a0000)?;
	let read = |i: usize, button: bool| -> Option<String> {
		let node = nodes[i];
		if node == 0 || rd(ram, node + 12)? & 1 == 0 { return Some(String::new()); }
		// The multi-line brief owns a separate text block. On first open
		// it followed the widget, but the vendor can recycle the two
		// allocations in reverse order. Other labels store text inline.
		let slot = if i == 17 { addr(ram,node+0x2c)?.checked_add(0x10)? } else { node+0x3c };
		let p = rd(ram, slot)?;
		if p == 0 { return Some(String::new()); }
		if button { crate::l10n::button(ram, p) } else { text(ram, p, 768) }
	};
	let label = |i: usize| read(i, false);
	let title = label(6)?;
	if title.is_empty() { return None; }
	Some(Facts {
		galaxy:None, title, select: read(7, true)?, vendor: read(9, true)?, operation: label(15)?,
		part: label(16)?, brief: label(17)?, amount: label(22)?, prize: label(23)?,
		rows, selected: selected as usize, picture: cache.read(ram, nodes[20]),
	})
}
