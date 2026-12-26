//! Annihilation Nation builds its own five-row window over two bit sets.
//! The menu widgets can be detached while the class still owns a selection.
//! Follow the same class query as the page, then read the current controller.
use super::{Site, View, Content, arena::Data, facts::{label, text}, imm, nh, rd};
use ee_oracle::cpu::Cpu;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct List {
	pub first:usize,
	pub selected:usize,
	pub total:usize,
	pub fresh:usize,
	pub id:u32,
	// A replacement challenge in the same slot can have the same caption.
	masks:[u32;2],
	cursor:u32,
	refresh:u32,
	object:u32,
}

fn addr(ram:&[u8], p:u32) -> Option<u32> {
	rd(ram,p).filter(|v| (0x100000..0x2000000).contains(v) && v&3==0)
}

// The two controllers share this page. Pick the same branch as its update
// handler using the overlay's comparison, including the relocated gp load.
pub(super) fn handles(ram:&[u8], s:Site) -> Option<bool> {
	let r = |a| rd(ram,a).unwrap_or_default();
	let d = s.draw;
	if r(d+0x198)>>16!=0x8f83 || r(d+0x208)>>16!=0x2402 || r(d+0x278)!=r(d+0x68)
		|| r(d+0x27c)!=r(d+0x6c) || r(d+0x280)!=0x2405000c { return None; }
	Some(rd(ram,s.gp.wrapping_add(imm(r(d+0x198))))?==imm(r(d+0x208)))
}

// Resolve the class map, local/global remap, and 36-byte callback record.
// The class returns a three-entry interface for query zero.
fn interface(ram:&[u8], s:Site, class:u32) -> Option<u32> {
	let r = |a| rd(ram,a).unwrap_or_default();
	let call = |a| (r(a)>>26==3).then(|| nh::jal_of(&r,a));
	let query = call(s.draw+0x6c)?;
	let dispatch = call(query+12)?;
	let find = call(dispatch+0x14)?;
	if r(query+4)!=0x00a0302d || r(query+16)!=0x0000282d || r(dispatch+0x24)!=0x8c420018
		|| r(find+0x14)!=0x90460000 || r(find+0x34)!=0x84640000 || r(find+0x44)!=0x24050024
		|| r(find+0x58)!=0x90620000 || r(find+0x7c)!=0x90620000 { return None; }
	let table = |hi:u32,lo:u32| nh::hi_lo(&r,find+hi,find+lo);
	let byte = |p:u32| ram.get(p as usize).copied().map(u32::from);
	let n = byte(table(0,8).checked_add(class)?)?;
	if n==255 { return None; }
	let key = rd(ram,table(0x1c,0x2c).checked_add(2*n)?)?&65535;
	let map = if key==class { table(0x40,0x48) } else { table(0x3c,0x6c) };
	let idx = byte(map.checked_add(n)?)?;
	let base = table(0x4c,0x54);
	if base!=table(0x70,0x78) || idx==255 { return None; }
	let get = addr(ram,base.checked_add(36*idx+0x18)?)?;
	if r(get)!=0x10a00003 || r(get+4)!=0x2403000c || r(get+16)>>16!=0x2782
		|| r(get+20)!=0x03e00008 || r(get+24)!=0xacc30000 { return None; }
	Some(s.gp.wrapping_add(imm(r(get+16))))
}

struct Records {
	names:u32,
	briefs:u32,
	wins:u32,
	rows:u32,
}

impl Records {
	fn read(ram:&[u8], draw:u32) -> Option<Self> {
		let r = |a| rd(ram,a).unwrap_or_default();
		if r(draw+0x54)!=0x92640038 || r(draw+0x58)!=0x24030024 || r(draw+0x68)>>26!=3
			|| r(draw+0xb8)>>26!=3 || r(draw+0x84)!=0x8e240014 || r(draw+0xd4)!=0x8e240018 { return None; }
		let names = nh::jal_of(&r,draw+0x68);
		let briefs = nh::jal_of(&r,draw+0xb8);
		let count = |p| nh::hi_lo(&r,p,p+4).wrapping_add(imm(r(p+12)));
		let wins = count(names);
		let rows = nh::hi_lo(&r,draw+0x5c,draw+0x64);
		if r(names+12)>>16!=0x9043 || r(briefs+12)!=r(names+12) || count(briefs)!=wins
			|| !(0x100000..0x2000000).contains(&wins) || !(0x100000..0x2000000).contains(&rows) { return None; }
		Some(Self {names,briefs,wins,rows})
	}

	fn caption(&self, ram:&[u8], s:Site, id:u32, brief:bool) -> Option<String> {
		// First attempts have distinct titles and descriptions on the first
		// four rows. Both helpers return their text IDs in the delay slots.
		let key = if id<4 && *ram.get((self.wins+id) as usize)?==0 {
			let p = if brief { self.briefs } else { self.names };
			let op = rd(ram,p+0x58+8*id)?;
			if op>>16!=0x2402 { return None; }
			imm(op)
		} else {
			rd(ram,self.rows+id*36+if brief {24} else {20})?
		};
		label(ram,s,key)
	}
}

fn window(ram:&[u8], s:Site, object:u32, input:u32) -> Option<(Vec<u32>,List)> {
	let p = addr(ram,object+0x68)?;
	let byte = |addr:u32| ram.get(addr as usize).copied().map(usize::from);
	let cursor = s.gp.wrapping_add(imm(rd(ram,input+0x58)?));
	let first = byte(s.gp.wrapping_add(imm(rd(ram,input+0x74)?)))?;
	let selected = byte(cursor)?;
	let id = byte(p+0x38)? as u32;
	let done = rd(ram,p+0x20)?;
	let new = rd(ram,p+0x24)?;
	let fresh = new.count_ones() as usize;
	let total = fresh+done.count_ones() as usize;
	if new&done!=0 || (new|done)>>31!=0 || fresh!=byte(p+0x3a)? || total-fresh!=byte(p+0x39)?
		|| selected<first || selected>=total || selected-first>=5 { return None; }
	let ids = [new,done].into_iter().flat_map(|mask| (0..31u32).filter(move |&i| mask&(1u32<<i)!=0))
		.skip(first).take(5).collect::<Vec<_>>();
	if ids.get(selected-first)!=Some(&id) { return None; }
	let refresh = nh::jal_of(&|a|rd(ram,a).unwrap_or_default(),input+0x94);
	Some((ids,List {first,selected,total,fresh,id,masks:[new,done],cursor,refresh,object}))
}

pub(super) fn read(ram:&[u8], s:Site) -> Option<View> {
	let r = |a| rd(ram,a).unwrap_or_default();
	let class = imm(r(s.draw+0x68));
	let api = interface(ram,s,class)?;
	let init = addr(ram,api)?;
	let input = addr(ram,api+4)?;
	if r(init+0x1c)>>16!=0x8f91 || r(init+0x28)!=0x8e300068 || r(init+0x30)>>16!=0x2404
		|| r(init+0x5c)>>16!=0x2404 || r(init+0x84)>>26!=3 || r(input+0x28)!=r(init+0x1c)
		|| r(input+0x38)!=0x8e300068 || r(input+0x58)>>16!=0x9382 || r(input+0x74)>>16!=0x9384
		|| r(input+0x94)!=r(init+0x84) || r(input+0x104)!=r(init+0x84)
		|| r(s.draw+0x818)>>16!=0x2404 || r(s.draw+0x1418)>>16!=0x2404 { return None; }
	let object = addr(ram,s.gp.wrapping_add(imm(r(init+0x1c))))?;
	if rd(ram,object+0xa8)?>>16!=class { return None; }
	let (ids,list) = window(ram,s,object,input)?;
	let records = Records::read(ram,list.refresh)?;
	let slots = ids.into_iter().map(|id| records.caption(ram,s,id,false)).collect::<Option<Vec<_>>>()?;
	let heading = slots.get(list.selected-list.first)?.clone();
	let brief = records.caption(ram,s,list.id,true)?;
	let wins = nh::hi_lo(&r,init+0x48,init+0x4c);
	let prize = nh::hi_lo(&r,init+12,init+16);
	let draw = list.refresh;
	if wins!=nh::hi_lo(&r,draw+0x124,draw+0x128) || prize!=nh::hi_lo(&r,draw+0x140,draw+0x144) { return None; }
	let completed = text(ram,wins,None)?;
	let amount = text(ram,prize,None)?;
	if completed.parse::<u8>().ok()?!=*ram.get((records.wins+list.id) as usize)? || amount.parse::<u32>().is_err() { return None; }
	let caption = |a| label(ram,s,imm(r(a)));
	let rows = vec![(caption(init+0x30)?,completed),(caption(s.draw+0x1418)?,amount)];
	let data = Data {slots,brief,vendor:super::facts::button_label(ram,s,imm(r(s.draw+0x818)))?,list:Some(list),picture:None};
	Some(View {site:s,title:caption(init+0x5c)?,heading,rows,content:Content::Arena(data)})
}

// As on Up/Down, change just the cursor within the already visible window,
// then call the original refresh. Starting a challenge stays with the game.
pub(super) fn point(c:&mut Cpu, list:List, index:usize) {
	if index>=5 || list.first+index>=list.total || list.first+index==list.selected { return; }
	let (r,pc,npc) = (c.r,c.pc,c.npc);
	c.mem.wr8(list.cursor,(list.first+index) as u8);
	nh::call(c,list.refresh,&[list.object]);
	(c.r,c.pc,c.npc) = (r,pc,npc);
	crate::nm1_hush::tick(rac_engine::ui::UiSound::Move);
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::story_menu::Kind;

	#[test]
	fn scroll_keeps_fresh_and_completed_order_and_trims_last_window() {
		let mut ram = vec![0u8;0x100100];
		let write = |ram:&mut [u8],p:usize,v:u32| ram[p..p+4].copy_from_slice(&v.to_le_bytes());
		let site = Site { kind:Kind::Arena,root:0,page:0,draw:0,input:0,gp:0x100,ui:0,bank:0,count:0 };
		write(&mut ram,0x368,0x100000);
		write(&mut ram,0x258,4);
		write(&mut ram,0x274,5);
		write(&mut ram,0x100020,3);
		write(&mut ram,0x100024,(1<<30)|(1<<19)|(1<<16)|(1<<15)|(1<<12)|(1<<5)|(1<<4));
		ram[0x104..0x106].copy_from_slice(&[7,4]);
		ram[0x100038..0x10003b].copy_from_slice(&[0,2,7]);
		let read = |b:&[u8]|window(b,site,0x300,0x200);
		let (ids,list) = read(&ram).unwrap();
		assert_eq!(ids,[16,19,30,0,1]);
		assert_eq!((list.first,list.selected,list.total),(4,7,9));
		ram[0x105] = 6;
		assert_eq!(read(&ram).unwrap().0,[30,0,1]);
		ram[0x105] = 2;
		assert!(read(&ram).is_none(),"selected row outside the visible five");
		ram[0x105] = 4;
		write(&mut ram,0x100020,0x11);
		assert!(read(&ram).is_none(),"a row appears in both lists");
	}
}
