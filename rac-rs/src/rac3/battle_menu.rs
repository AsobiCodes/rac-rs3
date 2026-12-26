//! Native Battle Missions and Galactic Map pickers, distinct from the Missions tab.
//! Physical navigation, confirm, exit and controller shortcuts go to the original
//! handler. Native hover and vendor actions run inside that handler. No pad pulses.
pub(crate) mod facts;
pub(crate) mod snapshot;
mod atlas;
mod regions;
use rac_engine::ui::orbit::galaxy as space;
mod galaxy;
pub(crate) mod page;
pub use page::{event, page, shown};
use crate::nm3_hand as nh;
use crate::pause_root::rd;
use ee_oracle::cpu::Cpu;
use facts::{Facts, Photo};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Debug)]
struct Site {
	page: u32,
	input: u32,
	list: u32,
	ui: u32,
	planets: Option<u32>,
}

fn addr(ram: &[u8], p: u32) -> Option<u32> {
	rd(ram, p).filter(|v| (0x100000..0x2000000).contains(v))
}

// Marcadia 0x1e0890. Identify the actual page by its title, class lookup,
// vendor branch and list getter, rather than a fixed level or page address.
fn decode(ram: &[u8], page: u32) -> Option<Site> {
	let input = addr(ram, page.checked_add(12)?)?;
    let draw = if crate::retail_ui::active() && rd(ram, page+4) == Some(0) && rd(ram,page+24) == Some(1) {
        input.checked_sub(0x858)?
    } else {
        addr(ram, page+4)?
    };
	decode_site(ram, page, draw, input)
}

fn decode_site(ram: &[u8], page: u32, draw: u32, input: u32) -> Option<Site> {
	if input == draw+0x858 { return galaxy::decode(ram,page,draw,input); }
	let r = |a| rd(ram, a).unwrap_or_default();
	if input != draw + 0x4e0 || r(draw + 0x18) != 0x240415e1 || r(input) != 0x27bdffe0
		|| r(input + 4) != 0x2405006c || r(input + 0x20) != 0x240419e1
		|| r(input + 0xc8) != 0x30420080 || r(input + 0xd8) != 0x24040002
		|| r(input + 0x144) != 0x8e420064 || r(input + 0x148) != 0x0040f809
		|| r(input - 0x94) >> 16 != 0x3c03 || r(input - 0x90) >> 16 != 0x2464
		|| ![0x1c, 0xd4, 0xdc, 0xe4, 0xec, 0xfc].iter().all(|off| {
			let a = input + *off;
			r(a) >> 26 == 3 && (0x100000..0x1fff000).contains(&nh::jal_of(&r, a))
		}) { return None; }
	let getter = nh::jal_of(&r, input + 0xfc);
	if r(getter + 0x10) >> 16 != 0x3c13 || r(getter + 0x2c) >> 16 != 0x2671
		|| r(getter + 0x98) != 0x8c82000c { return None; }
	let list = nh::hi_lo(&r, getter + 0x10, getter + 0x2c);
	let ui = nh::hi_lo(&r, input - 0x94, input - 0x90);
	(list < 0x400000 && ui < 0x400000).then_some(Site { page, input, list, ui, planets:None })
}

// PAL overlays relocate this pair with the pause root. At FlushCache the page
// record may not exist yet, so validate the code before installing the hand.
const DRAW_FROM_ROOT: u32 = 0x153c8;
pub fn flushed(c: &mut Cpu, roots: &[u32]) {
	for &root in roots {
		let map = root + 0xab80;
		if galaxy::decode(&c.mem.ram,0,map,map+0x858).is_some() {
			nh::install(c,map+0x858,"rc3_galaxy",hand);
		}
		let draw = root + DRAW_FROM_ROOT;
		let input = draw + 0x4e0;
		if decode_site(&c.mem.ram, 0, draw, input).is_some() {
			nh::install(c, input, "rc3_battle", hand);
		}
	}
}

#[derive(Clone, Copy, Debug)]
enum Action {
	Back,
	Move(usize),
	Vendor,
}

#[derive(Default)]
struct State {
	cache: Photo,
	latest: Option<Site>,
	frames: VecDeque<(u64, Arc<Facts>)>,
	request: Option<(Action, Arc<Facts>)>,
	pending: Option<(Action, Site)>,
	confirm_down: bool,
	travel: Option<u64>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn request(action: Action, facts: &Arc<Facts>) {
	if let Some(s) = STATE.lock().unwrap().as_mut() {
		if s.latest.is_some() {
			s.request = Some((action, facts.clone()));
		}
	}
}

fn active() -> bool {
	let site = STATE.lock().unwrap().as_ref().and_then(|s| s.latest);
	site.is_some_and(|s| nh::hooked(s.input))
}

fn picture(pic: u64) -> Option<Arc<Facts>> {
    if crate::retail_ui::locked(pic) { return snapshot::picker(pic); }
	let g = STATE.lock().unwrap();
	let s = g.as_ref()?;
	for lag in [1, 0, 2] {
		if let Some((_, f)) = s.frames.iter().rev().find(|(k, _)| Some(*k) == pic.checked_sub(lag)) {
			return Some(f.clone());
		}
	}
	None
}

pub fn field(ram: &[u8], field: u64, top: u32, modern: bool, shut: bool, _buttons: &mut u16) -> bool {
	let mut lock = STATE.lock().unwrap();
	let st = lock.get_or_insert_with(Default::default);
	st.pending = None;
	let ask = st.request.take();
	let before = st.latest.take();
	if st.frames.back().is_some_and(|(k, _)| *k > field) || !modern {
		*st = State::default();
	}
	if !modern || top == 0 || rd(ram, top) != Some(1) { return false; }
	let Some(site) = decode(ram, top) else { return false };
	if before != Some(site) { st.cache = Photo::default(); }
	let Some(f) = facts::read(ram, site, &mut st.cache) else { return false };
	if before != Some(site) && nh::log_on() {
		eprintln!("rac3: battle picker field {field} rows={} selected={} prize={} photo={}", f.rows.len(), f.selected, f.amount, f.picture.is_some());
	}
	if !shut && nh::hooked(site.input) && before == Some(site) {
		if let Some((action, shown)) = ask {
			if f.galaxy.is_some()==shown.galaxy.is_some() && f.rows.iter().map(|r| &r.name).eq(shown.rows.iter().map(|r| &r.name)) {
				if matches!(action, Action::Back) {
                    *_buttons |= crate::menu_keys::TRIANGLE;
                } else {
                    st.pending = Some((action, site));
                }
			}
		}
	}
	if let Some(ch) = f.galaxy.as_ref().filter(|_| !shut && before == Some(site)) { crate::level_gate::choice(ch.target(f.selected), _buttons); } // [P84 GATE]
	if f.galaxy.is_some() && crate::modern2_style::orbit() && !shut {
		let down = *_buttons & 0x40 != 0;
		if down && !st.confirm_down && before == Some(site) { st.travel = Some(field); }
		st.confirm_down = down;
	} else { st.travel = None; st.confirm_down = false; }
	st.latest = Some(site);
	if st.frames.len() == 32 { st.frames.pop_front(); }
	st.frames.push_back((field, Arc::new(f)));
	true
}

fn hand(c: &mut Cpu) -> bool {
	let Some((action, site)) = STATE.lock().unwrap().as_mut().and_then(|s| s.pending.take()) else { return false };
	if site.input != c.pc || c.g(4) as u32 != site.page || decode(&c.mem.ram, site.page) != Some(site)
		|| c.mem.rd32(site.page) != 1 { return false; }
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let j = |c: &Cpu, off: u32| nh::jal_of(&nh::reader(c), pc + off);
	match action {
		Action::Move(i) if site.planets.is_some() => {
			if i < c.mem.rd32(site.list+12) as usize {
				let setter = j(c,0x14)+0x98;
				nh::call(c,setter,&[site.list,i as u32]);
				crate::nm1_hush::tick(rac_engine::ui::UiSound::Move);
			}
		}
		Action::Vendor if site.planets.is_some() => {
			// The map binds Square to Missions, using a distinct constructor.
			let [get,push,mode,close] = [0x1594,0x159c,0x15a8,0x15b0].map(|off| j(c,off-0x858));
			let page = nh::call(c,get,&[]);
			nh::call(c,push,&[page]);
			nh::call(c,mode,&[1,u32::MAX]);
			nh::call(c,close,&[site.page]);
		}
		Action::Move(i) if i < c.mem.rd32(site.list + 12) as usize => {
			// Same cursor setter as the page initializer and update callback as Up/Down.
			let class = j(c, 0x1c);
			let obj = nh::call(c, class, &[0x19e1, 0x6c]);
			let setter = j(c, 0xfc) + 0x98;
			if let Some(update) = (0x100000..0x1ffff00).contains(&obj).then(|| addr(&c.mem.ram, obj + 0x64)).flatten() {
				if c.mem.rd32(update) >> 16 == 0x27bd {
					nh::call(c, setter, &[site.list, i as u32]);
					nh::call(c, update, &[]);
					crate::nm1_hush::tick(rac_engine::ui::UiSound::Move);
				}
			}
		}
		Action::Vendor => {
			// Square branch, 0x4a4734..0x4a4750. The game opens and closes its own pages.
			let [mode, get, push, close] = [0xd4, 0xdc, 0xe4, 0xec].map(|off| j(c, off));
			nh::call(c, mode, &[2]);
			let page = nh::call(c, get, &[]);
			nh::call(c, push, &[page]);
			nh::call(c, close, &[site.page]);
		}
		_ => {}
	}
	(c.r, c.pc, c.npc) = (r, pc, npc);
	false
}

#[cfg(test)]
mod tests;
