//! Modern selects an absolute row. The original handler stores the first
//! visible entry and the offset within its three-row window separately.
//! Hand off both words before it chooses the description and image.
use super::{live_place, lock, position, rd, Req, Source, STATE};
use crate::nm3_hand as nh;
use crate::pause_root::{UP, DOWN};
use ee_oracle::cpu::Cpu;

pub(super) const MOVES: u16 = UP | DOWN;

#[derive(Default)]
pub(super) struct Cursor {
	page: u32,
	target: Option<usize>,
	requested: u64,
	held: u16,
	repeat: u64,
}

impl Cursor {
	fn step(&mut self, field: u64, n: usize, observed: usize, bits: u16, req: Option<Req>) -> (usize,bool) {
		// A restore or transition can abandon a pending input handler.
		if self.target.is_some() && field.wrapping_sub(self.requested) >= 48 {
			self.target = None;
			self.held = 0;
		}
		let old = self.target.filter(|&t|t<n).unwrap_or(observed);
		let dir = bits & MOVES;
		let relative = |d| old.saturating_add_signed(d).min(n.saturating_sub(1));
		let selected = match req {
			Some(Req::Row(i)) if i < n => i,
			Some(Req::Scroll(steps)) => relative(steps),
			None if matches!(dir,UP|DOWN) && (dir != self.held || field >= self.repeat) => {
				self.repeat = field.saturating_add(if dir != self.held { 14 } else { 5 });
				relative(if dir == UP { -1 } else { 1 })
			}
			_ => old,
		};
		self.held = dir;
		if selected != old {
			// A reversal can return to the still-observed row during a
			// Classic slide. Keep that request until the handler accepts it.
			self.target = Some(selected);
			self.requested = field;
		}
		(selected,selected != old)
	}

	pub(super) fn select(&mut self, ram: &[u8], src: Source, field: u64, observed: usize,
		input: Option<(u32,u16,Option<Req>)>) -> (usize,bool,bool) {
		let Some((page,bits,req)) = input.filter(|&(p,_,_)|supported(ram,src,p)) else {
			*self = Self::default();
			return (observed,false,false);
		};
		if self.page != page { *self = Self { page, ..Self::default() }; }
		let (row,moved) = self.step(field,src.count as usize,observed,bits,req);
		(row,true,moved)
	}
}

// Resolve the window, count and slide flag from this overlay's scroll
// routine. A text-search fallback or a different layout stays read-only.
fn supported(ram: &[u8], src: Source, page: u32) -> bool {
	if page < 0x10_0000 || page as usize+0x24 > ram.len() || live_place(ram,src.root) != Some(src.place) { return false; }
	let input = crate::nm3_ms::input_of(src.root);
	let r = |a|rd(ram,a).unwrap_or_default();
	if r(page) != 1 || r(page+4) != src.root+super::MS_OFF || r(page+12) != input
		|| r(input+0x1a8)>>16 != 0x3c02 || r(input+0x1ac)>>16 != 0x8c42
		|| nh::hi_lo(&r,input+0x1a8,input+0x1ac) != page+0x20
		|| r(input+0x1b8)>>26 != 3 { return false; }
	let scroll = nh::jal_of(&r,input+0x1b8);
	let offset = r(input+0x34) as u16;
	r(scroll+0xe8) == r(input+0x34) && r(scroll+0xfc) == 0x2862_0003
		&& r(scroll+0x108) == 0x8f82_0000 | u32::from(offset.wrapping_sub(4))
		&& r(scroll+0x110) == 0x8f83_0000 | u32::from(offset.wrapping_sub(8))
}

fn destination(ram: &[u8], src: Source, page: u32, target: usize) -> Option<(u32,u32)> {
	if !src.current(ram,src.root) || !supported(ram,src,page)
		|| rd(ram,page+0x20)? != 0 || target >= src.count as usize { return None; }
	position(ram,src.place,src.count)?;
	let first = rd(ram,src.place+0x44)?;
	Some(nh::list_cursor(first,3,target as u32))
}

pub(crate) fn apply(c: &mut Cpu, page: u32) {
	let mut guard = lock(&STATE);
	let Some(st) = guard.as_mut() else { return };
	let (Some(src),Some(target)) = (st.source,st.cursor.target) else { return };
	let input = crate::nm3_ms::input_of(src.root);
	if page != st.cursor.page || c.pc != input || nh::gp_imm(c,input+0x34) != src.place+0x48 { return; }
	let ram = &c.mem.ram;
	let Some((first,row)) = destination(ram,src,page,target) else { return };
	if ram.get(src.list as usize..src.list as usize+st.data.len()) != Some(st.data.as_slice()) { return; }
	c.mem.wr32(src.place+0x44,first);
	c.mem.wr32(src.place+0x48,row);
	st.cursor.target = None;
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn quick_taps_wheel_and_click_do_not_wait_for_classic_slides() {
		let mut c = Cursor::default();
		let mut step = |f,at,b,req|c.step(f,27,at,b,req);
		assert_eq!(step(0,2,DOWN,None),(3,true));
		assert_eq!(step(1,2,0,None),(3,false));
		assert_eq!(step(2,2,DOWN,None),(4,true));
		assert_eq!(step(4,3,UP,None),(3,true));
		assert_eq!(step(5,3,0,Some(Req::Scroll(3))),(6,true));
		assert_eq!(step(6,3,0,Some(Req::Row(2))),(2,true));
		assert_eq!(step(8,3,0,None),(2,false));
		assert_eq!(step(10,2,0,Some(Req::Scroll(-100))),(0,true));
		assert_eq!(step(63,2,0,None),(2,false));
	}

	#[test]
	fn holding_repeats_once_per_interval_and_stops_at_the_end() {
		let mut c = Cursor::default();
		let mut observed = 0;
		let mut ticks = 0;
		for f in 0..180 {
			let (selected,moved) = c.step(f,27,observed,DOWN,None);
			assert!(selected <= 26);
			if f < 14 { assert_eq!(selected,1); }
			if moved { ticks += 1; }
			observed = selected;
			c.target = None;
		}
		assert_eq!((observed,ticks),(26,26));
		assert_eq!(c.step(180,27,26,UP,None).0,25);
	}

	#[test]
	fn quick_50_moves_to_fourth_and_last_then_back_without_a_hidden_pad_queue() {
		let Some(mut r) = crate::states::player_ram(50) else { return };
		let src = Source::locate(&r,0x499330).unwrap();
		let p = 0x1e09b8;
		let mut c = Cursor::default();
		let set = |r:&mut [u8],a:u32,n:u32|r[a as usize..a as usize+4].copy_from_slice(&n.to_le_bytes());
		for (t,b,req,target) in [(0,0,Some(Req::Row(0)),0),(1,0,Some(Req::Row(2)),2),(2,DOWN,None,3),
			(3,0,Some(Req::Scroll(24)),26),(4,UP,None,25),(5,0,Some(Req::Row(0)),0)] {
			let observed = position(&r,src.place,src.count).unwrap();
			assert_eq!(c.select(&r,src,t,observed,Some((p,b,req))),(target,true,true));
			let (first,row) = destination(&r,src,p,c.target.unwrap()).unwrap();
			set(&mut r,src.place+0x44,first);
			set(&mut r,src.place+0x48,row);
			c.target = None;
			assert_eq!(position(&r,src.place,src.count),Some(target));
			if target == 3 { assert_eq!((first,row),(1,2)); }
		}
		set(&mut r,p+0x20,1);
		c.select(&r,src,6,0,Some((p,DOWN,None)));
		c.select(&r,src,7,0,Some((p,UP,None)));
		assert_eq!(c.target,Some(0));
		assert_eq!(destination(&r,src,p,0),None);
		set(&mut r,p+0x20,0);
		assert_eq!(destination(&r,src,p,0),Some((0,0)));
		assert_eq!(destination(&r,src,p,27),None);
		set(&mut r,src.place+0x4c,0);
		assert_eq!(destination(&r,src,p,2),None);
		set(&mut r,src.place+0x4c,src.list);
		set(&mut r,p+12,0);
		assert_eq!(c.select(&r,src,8,2,Some((p,DOWN,None))),(2,false,false));
		assert!(c.target.is_none());
	}
}
