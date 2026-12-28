//! Native equipment vendor. One logical offer per displayed field, derived from
//! the live shop, inventory and localization database, independent of rendering.
use crate::pause_root::rd;
use crate::vendor_native::{self, Site};
use rac_engine::vendor_page::Facts;
use std::sync::{Arc, Mutex};
use std::collections::VecDeque;

#[path = "armor_shop.rs"]
pub(crate) mod armor_shop;

pub const BOLTS: u32 = 0x14_2660;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req { Tile(usize), Buy, Leave }

pub(crate) fn label(ram: &[u8], bank: u32, n: u32, id: u32) -> String {
	let row = (0..n).map(|i| bank + 16*i).find(|&p| rd(ram, p+4) == Some(id));
	let Some(bytes) = row.and_then(|p| rd(ram,p)).and_then(|p| ram.get(p as usize..)) else { return String::new() };
	let buf = &bytes[..bytes.len().min(512)];
	let buf = &buf[..buf.iter().position(|&b| b == 0).unwrap_or(buf.len())];
	// [b73 U] The bank separates paragraphs with 0x01 0x01 ("...electricity.\x01\x01Lock on mod enabled\x01\x01The Mega version")
	// [C save RAM 0x228f9cb]; [b73 M2] the shared reader (`l10n::chars`) makes each run of them (not an accent's code byte) one space.
	crate::l10n::text(buf).trim().to_owned()
}

/// `label` for the word on one of our buttons (`l10n::button`).
pub(crate) fn button(ram: &[u8], bank: u32, n: u32, id: u32) -> String {
	let row = (0..n).map(|i| bank + 16*i).find(|&p| rd(ram, p+4) == Some(id));
	row.and_then(|p| rd(ram,p)).and_then(|p| crate::l10n::button(ram, p)).unwrap_or_default()
}

// The game's tier lookup (Marcadia 0x42abe8) follows record links, not
// consecutive IDs. Some of these links point beyond the 156 inventory slots.
fn upgrade(ram: &[u8], items: u32, key: u32) -> Option<u32> {
	let record = |id: u32| (id < 255).then(|| items + id * 240);
	let mut p = record(key)?;
	for _ in 0..=8 {
		let prev = rd(ram, p+0x48)? & 0xffff;
		if prev == 0 { break; }
		p = record(prev)?;
	}
	if rd(ram, p+0x48)? & 0xffff != 0 { return None; }
	for _ in 0..5 {
		let next = rd(ram, p+0x46)? & 0xffff;
		if next == 0 { return None; }
		p = record(next)?;
	}
	(ram.get((p+1) as usize) == Some(&5)).then_some(p)
}

// The per-item ammo row precedes Max out Ammo. The game initializes the
// quantity on entry to confirmation and uses that live quantity on payment.
fn ammo_quote(ram: &[u8], s: Site, item: u32, key: u32, confirm: bool, bolts: i32) -> Option<(u32,u32)> {
	let prices = rd(ram, item+0x84)?;
	let ordinary = prices & 0xffff;
	let unit = if rd(ram, s.base+0x5c)? != 0 { prices >> 16 } else { ordinary };
	let cap = rd(ram, item+0x88)? >> 16;
	let have = rd(ram, 0x1427f0+key*4)?;
	let limit = cap.saturating_sub(have).min((bolts.max(0) as u32).checked_div(ordinary).unwrap_or(0));
	let n = if confirm { rd(ram, s.quantity)? } else { limit };
	if n == 0 || n > limit { return if confirm && crate::pause_root::draw::enabled() { None } else { Some((0,0)) }; }
	Some((n, n.checked_mul(unit)?))
}

// The price/name are from the same row, even on the first frame after a click.
// +8 stays set from entry through the closing animation. +0 = 2 persists after exit.
pub fn read(ram: &[u8], s: Site) -> Option<Facts> {
	let a = s.base;
	if !vendor_native::open(ram, s) { return None; }
	if crate::pause_root::draw::enabled() && (crate::orbit_passage::signal::unsupported(ram,a)
		|| (rd(ram,a+0x50)? == 0 && crate::orbit_c11::popup_active(ram, s))) { return None; }
	match rd(ram,a+0x50)? {
		3 => return armor_shop::read(ram, s),
		0 => {}
		_ => return None,
	}
	let count = rd(ram,a+0x740)? as usize;
	let sel = rd(ram,a+0x80)? as usize;
	let bank = rd(ram,s.bank)?;
	let n = rd(ram,s.len)?;
	// 32 inventory entries can contribute one refill and one upgrade each,
	// plus Max out Ammo and the optional extra row (Marcadia 0x4caa98).
	if !(1..=66).contains(&count) || sel >= count || n > 16384 || bank > 0x1fc0000 { return None; }
	let mut f = Facts { count, sel, bolts: rd(ram,BOLTS)? as i32, ..Facts::default() };
	let phase = rd(ram,a+0x84)?;
	let ammo_name = label(ram,bank,n,0x178);
	for i in 0..count {
		let row = a + 0x140 + i as u32 * 20;
		let key = rd(ram,row)?;
		if key >= 156 { return None; }
		let current = s.items + 240*u32::from(*ram.get((0x1425c0+key) as usize)?);
		let [gift, mega, all, extra] = rd(ram,row+16)?.to_le_bytes();
		let ammo = all == 1;
		let refill = !ammo && rd(ram,row+4)? & 255 == 1;
		let target = if mega == 1 { upgrade(ram,s.items,key) } else { Some(current) };
		let item = target.unwrap_or(current);
		// A mod's weapon looks and is called what it is in play. While the shop is open the game's memory holds the game's own version of it.
		let own = refill.then(|| crate::arsenal::own(key)).flatten().map(|(id, _)| s.items + 240*id).filter(|&r| ram.get(r as usize) == Some(&1));
		let model = (!ammo).then(|| crate::modern2_grid::model_class(ram, own.unwrap_or(item))).flatten();
		f.models.push(model);
		// If this level's bulk callback is unknown, let the original shop
		// handle that row. Other rows and armor use their usual handlers.
		if i == sel && ammo && !s.supports_bulk() { return None; }
		let title = if ammo { 0xbf0 } else { rd(ram,own.unwrap_or(item)+4)? };
		let mut name = label(ram,bank,n,title);
		if let Some(level) = own.and_then(|_| crate::arsenal::own_level(key)) { name = format!("{} {level}", crate::arsenal::bare_name(&name)); }
		if refill { name = format!("{ammo_name} · {name}"); }
		if i == sel {
			let desc = if ammo { 0x135a } else { rd(ram,own.unwrap_or(item)+60)? >> 16 };
			f.name = name.clone();
			f.desc = label(ram,bank,n,desc);
			f.ammo = ammo;
			f.confirm = phase == if ammo { 1 } else { 2 };
			// Only the explicit gift bit authorizes a zero-price purchase.
			// A missing tier, a different menu action or an empty quote does not.
			if extra == 0 && gift <= 1 && mega <= 1 && all <= 1 && target.is_some() {
				if !ammo {
					// The selected tier's disc class, independent of the model currently equipped.
					f.model = model;
				}
				if ammo {
					f.cost = rd(ram,a+0x754)?;
					if crate::orbit_c13::enabled() {
						if f.name.is_empty() || f.desc.is_empty() { return None; }
						f.pal_bulk = Some(crate::orbit_c13::bulk(ram,bank,n)?);
					}
				} else if refill {
					let (units, total) = ammo_quote(ram,s,item,key,f.confirm,f.bolts)?;
					f.cost = total;
					f.desc = format!("{ammo_name} × {units}");
				} else if gift == 1 && mega == 0 {
					f.free = true;
				} else {
					let price = rd(ram,item+0x7c)?;
					f.cost = if rd(ram,a+0x77c)? != 0 { price.saturating_mul(9)/10 } else { price };
				}
			}
		}
        if crate::orbit::enabled(){
            let quote=if i==sel { Some(f.cost) }
                else if extra!=0 || target.is_none(){None}
                else if ammo {rd(ram,a+0x754)}
                else if refill{ammo_quote(ram,s,item,key,false,f.bolts).map(|(_,n)|n)}
                else if gift==1 && mega==0{Some(0)}
                else{rd(ram,item+0x7c).map(|n|if rd(ram,a+0x77c)==Some(0){n}else{n.saturating_mul(9)/10})};
            f.prices.push(quote);
        }
        f.names.push(name);
	}
	Some(f)
}

#[derive(Default)]
struct State {
	shown: VecDeque<(u64, Option<Arc<Facts>>)>,
	request: Option<(Req, Arc<Facts>)>,
	pending: Option<(Req, Arc<Facts>)>,
	prev: u16,
	site: Option<Site>,
	/// [P91]
	exit: crate::vendor_exit::Exit,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn press(f: &Facts, edge: u16) -> Option<Req> {
	if edge & 0x10 != 0 { return Some(Req::Leave); }
	if edge & 0x40 != 0 && f.can_buy() { return Some(Req::Buy); }
	if f.confirm { return None; }
	if edge & 0x9000 != 0 && f.sel > 0 { return Some(Req::Tile(f.sel-1)); }
	if edge & 0x6000 != 0 && f.sel+1 < f.count { return Some(Req::Tile(f.sel+1)); }
	None
}

impl State {
	fn push(&mut self, field: u64, f: Option<Arc<Facts>>) {
		if self.shown.len() >= 64 { self.shown.pop_front(); }
		self.shown.push_back((field,f));
	}

	fn picture(&self, pic: u64) -> Option<Arc<Facts>> {
		// The field being presented may precede the game thread by several fields.
		for offset in [1,0,2] {
			let Some(key) = pic.checked_sub(offset) else { continue };
			if let Some((_,Some(f))) = self.shown.iter().rev().find(|(k,_)| *k == key) { return Some(f.clone()); }
		}
		None
	}
}

pub fn field(ram: &[u8], field: u64, modern: bool, shut: bool, buttons: &mut u16, sticks: &mut [u8;4], who: &dyn Fn() -> String) {
	let site = vendor_native::current().filter(|_| modern);
	// Resolve the appearance outside the vendor lock. A modal mod page
	// still needs the suit while it owns input and the shop is shut to keys.
	if site.is_some_and(|s| vendor_native::open(ram, s) && rd(ram, s.base + 0x50) == Some(0))
		&& crate::mods_omni::mods_running() && crate::orbit::enabled()
		&& rac_engine::devtune::f32("weapon_upright", 0.) > 0.5 {
		crate::orbit::vendor_suit(ram);
	}
	let mut guard = STATE.lock().unwrap();
	let st = guard.get_or_insert_with(State::default);
	if site != st.site || st.shown.back().is_some_and(|(k,_)| *k > field) {
		*st = State {site, ..Default::default()};
	}
	let visible = st.shown.back().is_some_and(|(_,f)| f.is_some());
	let offer = site.and_then(|s| read(ram,s)).map(Arc::new);
	st.push(field,offer.clone());
	st.pending = None;
	let click = st.request.take();
	let Some(f) = offer else {
		if visible && crate::nm3_hand::log_on() {
			eprintln!("rac3: vendor: closed at field {field}, longest time without our hand {} fields", st.exit.most);
		}
		st.exit.closed();
		if visible {
			crate::nm2_pause::hold_eat(st.prev & *buttons);
			*buttons &= !st.prev;
		}
		return;
	};
	if f.armor { crate::modern2_vendor_page::armor_pose(ram); }
	if !visible && crate::nm3_hand::log_on() {
		eprintln!("rac3: native vendor field {field} rows {:?} price {} bolts {}", f.names, f.cost, f.bolts);
	}
	let mut pad = *buttons;
	if sticks[2] < 48 || sticks[3] < 48 { pad |= 0x8000; }
	if sticks[2] > 208 || sticks[3] > 208 { pad |= 0x2000; }
	let edge = if visible { pad & !st.prev } else { 0 };
	st.prev = pad;
	if st.exit.past(field, crate::vendor_net::presses(), edge != 0, shut) {
		eprintln!("rac3: vendor: field {field}: a press did not reach the shop, held by: {}", who());
	}
	if !shut && visible && site.is_some_and(|s| crate::orbit_c11::retail_pad(ram, s)) {
		st.exit.aside();
		// [0.6.2 J] The game's own message in the shop knows only Cross: the back key closes it too.
		if *buttons & 0x10 != 0 && site.is_some_and(|s| crate::orbit_c11::popup_active(ram, s)) { *buttons = *buttons & !0x10 | 0x40; }
		return;
	}
	let raw = *buttons;
	*buttons = 0;
	*sticks = crate::modern_open::CENTRE;
	if !shut && visible && site.is_some_and(|s| rd(ram,s.base) == Some(1)) {
		// The native hand handles navigation and decisions, never quantity or VR.
		// Leave just those physical bits to the original handler, including repeat.
		if crate::pause_root::draw::enabled() && click.is_none() && pad & 0x50 == 0
			&& let Some(s) = site.filter(|_| !f.armor && !f.ammo)
		{
			let row = s.base + 0x140 + 20 * f.sel as u32;
			if f.confirm && ram.get((row + 4) as usize) == Some(&1) {
				*buttons = raw & 0xa000;
			} else if rd(ram, s.base + 0x84) == Some(0) && rd(ram, 0x1d545c) == Some(3) {
				*buttons = raw & 0x80;
			}
		}
	}
	if !shut && visible && site.is_some_and(|s| rd(ram,s.base) == Some(1)) {
		st.pending = press(&f,edge).map(|r| (r,f.clone())).or(click.clone());
	}
	if shut {
		return st.exit.aside();
	}
	// [P91] A Back waits while the shop opens and until our hand took it; a hand that does not run is passed by (vendor_exit.rs).
	let ready = visible && site.is_some_and(|s| rd(ram,s.base) == Some(1));
	// A click belongs to the question it was drawn with: a No to one that is answered already must not close the shop.
	let back = match &click {
		_ if !visible => None,
		_ if edge & 0x10 != 0 => Some(question(&f)),
		Some((Req::Leave, drawn)) => Some(question(drawn)),
		_ => None,
	};
	match st.exit.step(field, crate::vendor_exit::runs(), ready, question(&f), back) {
		crate::vendor_exit::Do::Nothing => {}
		crate::vendor_exit::Do::Ask => st.pending = Some((Req::Leave, f)),
		crate::vendor_exit::Do::Triangle(first) => {
			if first {
				eprintln!("rac3: vendor: field {field}: our hand does not run, the game's shop gets the Back itself ({})", who());
			}
			st.pending = None;
			*buttons = 0x10;
		}
	}
}

pub fn picture(pic: u64) -> Option<Arc<Facts>> {
	if crate::pause_root::draw::enabled() {
		return crate::orbit_passage::signal::shop_picture(pic).or_else(||crate::retail_ui::pages::shop(pic));
	}
	STATE.lock().unwrap().as_ref()?.picture(pic)
}

/// The current game field owns input, even when an older picture is on
/// screen. Classic mode and closed shops have no current Modern offer.
pub(crate) fn current_offer(site: Site) -> Option<Arc<Facts>> {
	let state = STATE.lock().unwrap();
	let s = state.as_ref().filter(|s| s.site == Some(site))?;
	s.shown.back()?.1.clone()
}

/// [P83] Our shop page is up.
pub(crate) fn open() -> bool {
	vendor_native::current().and_then(current_offer).is_some()
}

/// [P91] Which question is up: 0 = none, else the row it is about + 1.
pub(crate) fn question(f: &Facts) -> u64 {
	if f.confirm { f.sel as u64 + 1 } else { 0 }
}

/// [P91] The game's shop closed or took the No: the Back is done.
pub(crate) fn left() {
	if let Some(s) = STATE.lock().unwrap().as_mut() {
		s.exit.taken();
	}
}

/// [P83] The shop's PC side starts anew.
pub(crate) fn restart() {
	*STATE.lock().unwrap() = None;
}

pub fn request(r: Req, f: &Arc<Facts>) {
	if f.confirm && matches!(r, Req::Tile(_)) { return; }
	if let Some(s) = STATE.lock().unwrap().as_mut() {
		if matches!(r, Req::Tile(_)) && matches!(&s.request, Some((Req::Buy | Req::Leave, _))) { return; }
		s.request = Some((r,f.clone()));
	}
}

pub fn take() -> Option<(Req, Arc<Facts>)> {
	let mut guard = STATE.lock().unwrap();
    let state = guard.as_mut()?;
    state.pending.take()
}

#[cfg(test)]
#[path = "modern2_vendor_tests.rs"]
mod tests;
