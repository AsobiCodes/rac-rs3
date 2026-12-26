//! The comic uses a standalone three-action page, outside the usual pause
//! stack. Its own picker and close routine still perform all game actions.
mod page;
pub use page::{event, page, shown};
use crate::{nm2_pause as pause, nm3_hand as nh, pause_root::rd};
use ee_oracle::cpu::Cpu;
use std::collections::VecDeque;
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Site {
	draw: u32,
	page: u32,
	rows: u32,
	close: u32,
}

const INPUT: u32 = 0x4b0;
const ACTIONS: [u32;3] = [0x88,0x60,0x30];

// Derive gp from the row callback address in Cross, then the page address
// from its allocator. The neighboring ordinary root can also be present.
fn decode(ram:&[u8], root:u32) -> Option<Site> {
	let h = root.checked_add(0x4408).filter(|v| (0x400000..0x1800000).contains(v))?;
	let r = |a| rd(ram,a).unwrap_or_default();
	if r(h) != 0x27bdffb0 || r(h+INPUT) != 0x27bdffe0 || r(h+0x4d4) != 0x30834000
		|| r(h+0x4f4) != 0x28430003 || r(h+0x57c) != 0x30820040 || r(h+0x598) != 0x90620008
		|| r(h+0x5a4)>>16 != 0x3c02 || r(h+0x5a8)>>16 != 0x2442
		|| r(h+0x5bc) != 0x0040f809 || r(h+0x5e4) != 0x30820910 || r(h+0x5c4) != r(h+0x604)
		|| r(h+0x5c4)>>26 != 3 || r(h+0x4e0)>>16 != 0x2791 || r(h+0x4ec)>>16 != 0x8f82
		|| r(h+0x734)>>16 != 0x2784 || nh::hi_lo(&r,h+0x710,h+0x724) != h
		|| r(h-0x58) != 0x24020002 || r(h-0x28) != 0x24020003 || r(h-0x4c) != r(h-0x1c)
		|| r(h-0x4c)>>16 != 0xa062 { return None; }
	let rows = nh::hi_lo(&r,h+0x5a4,h+0x5a8).checked_sub(12)?;
	let gp = rows.wrapping_sub(pause::imm(r(h+0x4e0)));
	let page = gp.wrapping_add(pause::imm(r(h+0x734)));
	let close = nh::jal_of(&r,h+0x5c4);
	if !(0x100000..0x400000).contains(&rows) || !(0x100000..0x400000).contains(&page)
		|| !(0x400000..0x1800000).contains(&close) || gp.wrapping_add(pause::imm(r(h+0x4ec))) != rows+48 {
		return None;
	}
	Some(Site { draw:h, page, rows, close })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct View {
	site:Site,
	cur:usize,
	live:[bool;3],
	ask:Option<usize>,
	pal:Option<crate::orbit_c13::Labels<6>>,
}

fn read(ram:&[u8], site:Site) -> Option<View> {
	let Site { draw, page, rows, .. } = site;
	if rd(ram,page)? != 1 || rd(ram,page+4)? != draw || rd(ram,page+12)? != draw+INPUT
		|| rd(ram,page+24)? != 1 { return None; }
	let cur = rd(ram,rows+48)? as usize;
	let mut live = [false;3];
	for (i,offset) in ACTIONS.into_iter().enumerate() {
		let row = rows+i as u32*16;
		if rd(ram,row)? != 0xd000c+i as u32 || rd(ram,row+12)? != draw-offset { return None; }
		live[i] = *ram.get(row as usize+8)? != 0;
	}
	let pal = if crate::orbit_c13::enabled() {
		Some(crate::orbit_c13::comic(ram,draw.checked_sub(0x4408)?,rows)?)
	} else { None };
	(cur<3 && live[cur]).then_some(View { site,cur,live,ask:None,pal })
}

static ACTIVE:AtomicBool = AtomicBool::new(false);
static SITES:Mutex<Vec<Site>> = Mutex::new(Vec::new());

pub fn active() -> bool { ACTIVE.load(Ordering::Relaxed) }

pub fn flushed(c:&mut Cpu, roots:&[u32]) {
	crate::story_menu::flushed(c, roots);
	let mut sites = SITES.lock().unwrap();
	sites.clear();
	for &root in roots {
		if let Some(site) = decode(&c.mem.ram,root) {
			nh::install(c,site.draw+INPUT,"rc3_comic_pause",hand);
			sites.push(site);
		}
	}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Action { Move(usize), Pick(usize), Accept, Back }

#[derive(Default)]
struct State {
	frames:VecDeque<(u64,View)>,
	latest:Option<View>,
	prev:u16,
	request:Option<(View,Action)>,
	pending:Option<(Site,Action)>,
}
static STATE:Mutex<Option<State>> = Mutex::new(None);

fn request(f:View,a:Action) {
	if let Some(s) = STATE.lock().unwrap().as_mut() {
		let Some(now) = s.latest else { return };
		let explicit = matches!(a, Action::Move(_) | Action::Pick(_));
		if now == f || (explicit && now.ask.is_none() && f.ask.is_none() && now.site == f.site && now.live == f.live) {
			// A move over the next row must never displace a queued click.
			if matches!(a, Action::Move(_)) && s.request.is_some_and(|(_,old)| !matches!(old, Action::Move(_))) { return; }
			s.request = Some((now,a));
		}
	}
}

fn picture(pic:u64) -> Option<View> {
	let guard = STATE.lock().unwrap();
	let s = guard.as_ref()?;
	[1,0].into_iter().find_map(|lag| s.frames.iter().rev()
		.find(|(k,_)| Some(*k)==pic.checked_sub(lag)).map(|(_,f)| *f))
}

fn decide(f:&mut View, action:Action) -> Option<Action> {
	match (f.ask,action) {
		(Some(i),Action::Accept) if f.live[i] && f.cur==i => {
			f.ask = None;
			Some(Action::Pick(i))
		}
		(Some(_),Action::Back) => { f.ask = None; None }
		(Some(_),_) => None,
		(None,Action::Accept) => { let i = f.cur; decide(f,Action::Pick(i)) }
		(None,Action::Back) => Some(Action::Pick(0)),
		(None,Action::Move(i) | Action::Pick(i)) if f.live.get(i)==Some(&true) => {
			f.cur = i;
			if f.pal.is_none() && matches!(action,Action::Pick(_)) && i != 0 {
				f.ask = Some(i);
				Some(Action::Move(i))
			} else { Some(action) }
		}
		_ => None,
	}
}

pub fn field(ram:&[u8], field:u64, modern:bool, shut:bool, buttons:&mut u16, sticks:&mut [u8;4]) {
	let view = if modern { SITES.lock().unwrap().iter().find_map(|&s| read(ram,s)) } else { None };
	let previous = ACTIVE.swap(view.is_some(),Ordering::Relaxed);
	if !previous && view.is_none() && modern { return; }
	let mut state = STATE.lock().unwrap();
	let s = state.get_or_insert_with(Default::default);
	if !modern || s.frames.back().is_some_and(|(k,_)| *k>=field || field-*k>64) { *s = State::default(); }
	let prev = s.latest.take();
	let request = s.request.take();
	s.pending = None;
	let Some(mut f) = view else { return };
	let raw = *buttons;
	let edge = if prev.is_some_and(|p| p.site==f.site) { raw & !s.prev } else { 0 };
	s.prev = raw;
	f.ask = prev.filter(|p| p.pal==f.pal && p.site==f.site && p.cur==f.cur && p.live==f.live).and_then(|p| p.ask);
	let mouse = request.filter(|(v,_)| *v==f).map(|(_,a)| a);
	if !shut {
		let back = edge & 0x910 != 0;
		let action = if f.ask.is_some() && back { Some(Action::Back) }
			else if edge & 0x40 != 0 && !back { Some(Action::Accept) }
			else if !back { mouse } else { None };
		// Physical Up/Down and closing a list still use the game's routine.
		// Confirmations freeze it, including analog navigation.
		if f.ask.is_some() || action.is_some() || raw & 0x40 != 0 {
			pause::hold_eat(raw);
			*buttons = 0;
			*sticks = crate::modern_open::CENTRE;
		}
		if let Some(a) = action.and_then(|a| decide(&mut f,a)) { s.pending = Some((f.site,a)); }
	}
	s.latest = Some(f);
	if s.frames.len()==64 { s.frames.pop_front(); }
	s.frames.push_back((field,f));
}

fn hand(c:&mut Cpu) -> bool {
	let Some((site,action)) = STATE.lock().unwrap().as_mut().and_then(|s| s.pending.take()) else { return false };
	if c.pc != site.draw+INPUT || c.g(4) as u32 != site.page || decode(&c.mem.ram,site.draw-0x4408) != Some(site) { return false; }
	let Some(f) = read(&c.mem.ram,site) else { return false };
	let (Action::Move(i)|Action::Pick(i)) = action else { return false };
	if f.live.get(i)!=Some(&true) { return false; }
	c.mem.wr32(site.rows+48,i as u32);
	if matches!(action,Action::Pick(_)) {
		let (r,pc,npc) = (c.r,c.pc,c.npc);
		nh::call(c,site.draw-ACTIONS[i],&[]);
		nh::call(c,site.close,&[site.page]);
		(c.r,c.pc,c.npc) = (r,pc,npc);
	}
	false
}

#[cfg(test)]
mod tests;
