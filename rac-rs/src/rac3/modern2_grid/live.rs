//! Resolve grid addresses from the active overlay. The old cursor marker was an
//! unrelated texture pointer and was absent on Tyhrranosis (player save 39).
use super::*;
use crate::{menu_sites, nm2_pause::imm, nm3_hand::{hi_lo,jal_of}, nm4_grid as nm};

#[derive(Clone, Copy)]
pub(super) struct Grid {
	table: u32,
	owned: u32,
	order: u32,
	xy: u32,
	weapon_xy: Option<u32>,
}

fn xy(ram: &[u8], gp: u32, at: u32, x: u32, y: u32) -> Option<u32> {
	let addr = |o| rd(ram,at+o).map(|w|gp.wrapping_add(imm(w)));
	let a = addr(x)?;
	(addr(y)? == a+4).then_some(a)
}

impl Grid {
	pub(super) fn read(ram: &[u8], root: u32) -> Option<Self> {
		let gp = menu_sites::pause_gp(ram,root)?;
		let r = |a| rd(ram,a).unwrap_or_default();
		let at = nm::input_of(nm::Kind::Gadgets,root);
		if !nm::shape_ok(&r,nm::Kind::Gadgets,at) { return None; }
		// The handler calls item(x,y) = ids[y*5+x]. This is the same
		// table used for choosing a gadget, including the two Clank packs.
		let item = jal_of(&r,at+0x218);
		if r(item) != 0x00051080 || r(item+4)>>16 != 0x2783 || r(item+8) != 0x00451021
			|| r(item+24) != 0x03e00008 || r(item+28) != 0x8c820000 { return None; }
		let order = gp.wrapping_add(imm(r(item+4)));
		let table = hi_lo(&r,at+0x294,at+0x29c);
		let owned = hi_lo(&r,at+0x224,at+0x228);
		if !refill_table_ok(ram, table) || !(0x100000..0x2000000).contains(&owned) { return None; }
		let weapon = nm::input_of(nm::Kind::Weapons,root);
		let weapon_xy = if nm::shape_ok(&r,nm::Kind::Weapons,weapon) { xy(ram,gp,weapon,0x104,0xc4) } else { None };
		Some(Self { table, owned, order, xy:xy(ram,gp,at,0xbc,0xc8)?, weapon_xy })
	}

	pub(super) fn cursor(self, ram: &[u8], kind: Kind) -> Option<u32> {
		let a = match kind { Kind::Gadgets => self.xy, Kind::Weapons => self.weapon_xy?, _ => return None };
		let (x,y) = (rd(ram,a)? as usize,rd(ram,a+4)? as usize);
		(x < kind.cols() && y < 2 && y*kind.cols()+x < kind.cells()).then_some(a)
	}

	pub(super) fn gadgets(self, ram: &[u8], bank: Option<(u32,u32)>) -> Option<Vec<Cell>> {
		let (start, n) = bank?;
		(0..9).map(|k| {
			let i = rd(ram,self.order + 4*k)?;
			if !(1..0xa0).contains(&i) { return Some(Cell::default()); }
			if b(ram, self.owned+i) == 0 { return Some(Cell::default()); }
			let rec = self.table + REC*i;
			// [b70 M1] A name that cannot be read is a placeholder cell, not a reason to drop the whole modern grid.
			let name = rd(ram,rec+4).and_then(|id|text(ram,start,n,id)).unwrap_or_else(|| { crate::modern_open::note_fallback("gadgets", "item name missing (placeholder)"); format!("#{i:x}") });
			Some(Cell { item:i, name, model:model_class(ram,rec), ..Cell::default() })
		}).collect()
	}
}

pub(super) fn tables(st: &mut State, ram: &[u8], root: u32, field: u64, grid: Option<Grid>) {
	if let Some(g) = grid {
		st.table = g.table;
	} else if st.table == 0 || !table_ok(ram, st.table) {
		st.table = st.g_table.run(field, || find_table(ram)).unwrap_or(0);
	}
	if let Some(bank) = menu_sites::text_bank(ram,root) {
		if st.names != Some(bank) { st.desc = Default::default(); }
		st.names = Some(bank);
	} else if st.names.is_none_or(|(s, _)| rd(ram,s+8) != Some(u32::MAX)) {
		st.names = st.g_names.run(field, || find_text_anchor(ram, TEXT_RANGE).map(|a| text_table(ram, a)));
	}
}

pub(super) fn description(ram: &[u8], st: &State, cell: Option<&Cell>) -> Option<String> {
	let cell = cell?;
	let (start,n) = st.names?;
	let item = cell.item;
	if !(1..=0xff).contains(&item) { return None; }
	let slot = u32::from(b(ram, SLOT+item));
	let own = crate::arsenal::own(item).map(|(r,_)| r).filter(|&r| b(ram,st.table+REC*r) == 1);
	let rec = st.table + REC*if let Some(r) = own { r } else if matches!(st.kind,Kind::Weapons | Kind::Quick) && slot != 0 && slot < 255 && b(ram,st.table+REC*slot) == 1 { slot } else { item };
	let id = rd(ram,rec+0x3c)? >> 16;
	if id == 0 || id >= 0x2000 { return None; }
	crate::modern2_ms::long_text(ram,start,n,id)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn refractor_selected_on_tyhrranosis_without_legacy_marker() {
		let Some(ram) = crate::states::player_ram(39) else { return };
		let root = 0x499330;
		assert_eq!(page_kind(&ram,0x1e08b0,root),Some(Kind::Gadgets));
		assert!(find_gadget_cursor(&ram,root).is_none());
		let g = Grid::read(&ram,root).unwrap();
		assert_eq!(g.cursor(&ram,Kind::Gadgets),Some(0x1d86a8));
		let mut st = State { kind:Kind::Gadgets, ..State::default() };
		tables(&mut st,&ram,root,100,Some(g));
		let v = g.gadgets(&ram,st.names).unwrap();
		assert_eq!(v.iter().map(|c| c.item).collect::<Vec<_>>(),[18,0,30,0,0,0,0,3,2]);
		assert_eq!(v[0].name,"Refractor");
		assert_eq!(v[0].model,Some(0x185e));
		assert_eq!(v[2].name,"Tyhrra-Guise");
		assert_eq!(v[7].name,"Thruster-Pack");
		assert_eq!(v[8].name,"Heli-Pack");
		assert!(description(&ram,&st,v.first()).unwrap().contains("traversal challenges"));
	}
}
