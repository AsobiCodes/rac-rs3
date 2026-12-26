//! [PC] [b26 P2f] R&C3's Modern 2.0 Missions page, GAME-THREAD side (twin of modern2_help.rs: the retail page keeps running underneath,
//! its input handler updates the transient selection and handles Back, Close and tabs in nm3_ms.rs).
//! - The page handler is the root handler + 0xeba0 (modern2_grid.rs facts).
//! - The input handler reads the cursor and list as adjacent gp-relative words.
//!   The list origin, count and location precede them. These move between overlays.
//!   Quick 50 has origin 7 plus local row 2. Looking at row 2 alone discards
//!   the actual selection and rejects both correct image indices.
//! - Each 20-byte record holds a title id, flags, description id, picture number and level.
//!   Active, optional and completed records share the same list (24 entries in save 38).
use crate::pause_root::{decode, find_text_anchor, rd, text, text_table, TEXT_RANGE};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

mod art;
pub(crate) use art::chart;
pub(crate) mod empty;
pub(crate) mod cursor;

pub const MS_OFF: u32 = 0xeba0;
const ENT: u32 = 0x14;
const MAX_ENTRIES: u32 = 128;
#[cfg(test)]
const HEAP: (u32, u32) = (0x40_0000, 0xa0_0000);
const PLACE_RANGE: (usize, usize) = (0x1c_0000, 0x26_0000);
const PLACEHOLDER: &[u8] = b"DESC DESC\0";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mission {
	pub id: u32,
	pub title: String,
	pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Facts {
	pub selected: usize,
	pub photo: Option<std::sync::Arc<crate::icons::Img>>,
	pub panorama: Option<std::sync::Arc<crate::icons::Img>>,
	/// Retail display order, including optional and completed objectives.
	pub missions: Vec<Mission>,
	pub desc: String,
	pub completed_text: bool,
	/// "Nabla Forest, Florana": the retail place line.
	pub place: String,
	pub planet: u32,
}

impl Facts {
	/// (place, planet) split of the retail line at its last comma.
	pub fn place_parts(&self) -> (String, String) {
		match self.place.rsplit_once(',') {
			Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
			None => (self.place.clone(), String::new()),
		}
	}
	/// The current mission's text id (0 = none): the picture key.
	#[cfg(test)]
	pub fn cur_id(&self) -> u32 {
		self.missions.get(self.selected).map_or(0, |m| m.id)
	}
}

/// PAL quick 69 has all three high words in one list. Only the low byte denotes completion.
/// The entry flags of the entry at `a` (None: not an objective entry).
fn flags(ram: &[u8], a: u32) -> Option<u32> {
	let (id, f) = (rd(ram, a)?, rd(ram, a + 4)?);
	// [b70 M1] Only the id and planet ranges decide "an entry"; any high flag byte is accepted (b57: 0x70 was rejected and the retail page came back).
	((0x100..0x2000).contains(&id) && rd(ram, a+0x10).is_some_and(|p| p < 0x100)).then_some(f & 0xff)
}

/// `a` starts the list: a current entry (flag 0) with a planet number.
#[cfg(test)]
pub fn is_list(ram: &[u8], a: u32) -> bool {
	flags(ram, a) == Some(0) && rd(ram, a + 0x10).is_some_and(|p| (1..64).contains(&p)) && rd(ram, a + 8).is_some_and(|d| d != 0)
}

#[cfg(test)]
pub fn find_list(ram: &[u8]) -> Option<u32> {
	(HEAP.0..HEAP.1.min(ram.len() as u32)).step_by(4).find(|&a| rd(ram, a + 4) == Some(0x0080_0100) && is_list(ram, a))
}

/// The place string's address: after the placeholder and a run of 0xff bytes.
pub fn find_place(ram: &[u8]) -> Option<u32> {
	let hi = PLACE_RANGE.1.min(ram.len());
	let m = ram.get(PLACE_RANGE.0..hi)?;
	let p = m.windows(PLACEHOLDER.len()).position(|w| w == PLACEHOLDER)? + PLACEHOLDER.len();
	let f = m.get(p..p + 24)?.windows(4).position(|w| w == [0xff; 4])? + p + 4;
	Some((PLACE_RANGE.0 + f) as u32)
}

pub fn place_at(ram: &[u8], a: u32) -> String {
	let Some(buf) = ram.get(a as usize..a as usize + 64) else { return String::new() };
	let Some(n) = buf.iter().position(|&b| b == 0) else { return String::new() };
	if n == 0 || buf[..n].iter().any(|b| *b < 0x20) { return String::new(); }
	decode(&buf[..n])
}

fn read_rows(ram: &[u8], list: u32, place: u32, table: Option<(u32, u32)>, count: u32, selected: usize, tables: Option<crate::sk_desc::Tables>) -> Option<Facts> {
	let (start, n) = table?;
	if !(1..=MAX_ENTRIES).contains(&count) || selected >= count as usize || list as usize >= ram.len() { return None; }
	let mut missions = Vec::new();
	for k in 0..count {
		let a = list + ENT * k;
		let Some(id) = rd(ram, a) else { break };
		// [b70 M1] An unreadable title or unknown flags is a placeholder row, never a reason to hand the page back to retail.
		if crate::pause_root::draw::enabled() && flags(ram, a).is_none() { return None; }
		let f = flags(ram, a).unwrap_or(0);
		let title = text(ram, start, n, id).unwrap_or_else(|| { crate::modern_open::note_fallback("missions", "row title missing (placeholder)"); format!("#{id:x}") });
		missions.push(Mission { id, title, done: f != 0 });
	}
	let mut view = Facts { missions, ..Default::default() };
	select(ram, list, place, (start,n), selected, tables, &mut view)?;
	Some(view)
}

/// The cursor is relative to the three visible rows. Row two stays selected
/// as the origin advances through the rest of the list.
fn position(ram: &[u8], place: u32, count: u32) -> Option<usize> {
	let first = rd(ram,place+0x44)?;
	let row = rd(ram,place+0x48)?;
	let selected = first.checked_add(row)?;
	(row < 3 && selected < count).then_some(selected as usize)
}

fn select(ram: &[u8], list: u32, place: u32, (start,n): (u32,u32), selected: usize,
	tables: Option<crate::sk_desc::Tables>, view: &mut Facts) -> Option<()> {
	let cur = view.missions.get(selected)?;
	let a = list+ENT*selected as u32;
	let dsc = rd(ram,a+8)?;
	let planet = rd(ram,a+16)?;
	let direct=long_text(ram,start,n,dsc);
    view.completed_text=crate::c09_menu::mission(dsc,direct.as_deref());
    view.desc = direct.or_else(|| {
		if crate::pause_root::draw::enabled() { return None; }
		// Completed objectives can have no description. The next string
		// is sometimes the title of a different objective.
		let alt = cur.id.checked_add(1)?;
		if view.missions.iter().any(|m|m.id==alt) { return None; }
		long_text(ram,start,n,alt)
	}).unwrap_or_default();
	view.place = tables.and_then(|t|t.mission_place(ram,planet)).unwrap_or_else(||place_at(ram,place));
	view.planet = planet;
	view.selected = selected;
	view.photo = None;
	view.panorama = None;
	Some(())
}

#[cfg(test)]
fn read(ram: &[u8], list: u32, place: u32, table: Option<(u32,u32)>) -> Option<Facts> {
	read_rows(ram,list,place,table,MAX_ENTRIES,0,None)
}

/// Like pause_root::text but for a long string (a description: up to 400 bytes).
pub fn long_text(ram: &[u8], start: u32, n: u32, id: u32) -> Option<String> {
	let a = (0..n).map(|k| start + 16 * k).find(|&a| rd(ram, a + 4) == Some(id))?;
	let p = rd(ram, a)? as usize;
	if p < 0x100000 || p >= ram.len() { return None; }
	let s = decode(ram.get(p..(p + 400).min(ram.len()))?);
	(!s.is_empty()).then_some(s)
}

/// A window request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
	Back,
	Tab(usize),
	Row(usize),
	Scroll(isize),
}

#[derive(Default)]
struct State {
	source: Option<Source>,
	data: Vec<u8>,
	view: Option<Arc<Facts>>,
	cursor: cursor::Cursor,
	warm: bool,
	lookup: Option<u64>,
	photo: crate::menu_sites::Photo,
	panorama: crate::menu_sites::Photo,
	prev: u16,
	seq: u32,
	was_up: bool,
	eat: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Source {
	root: u32, list: u32, place: u32, count: u32,
	bank: (u32,u32),
}

fn live_place(ram: &[u8], root: u32) -> Option<u32> {
	let gp = crate::menu_sites::pause_gp(ram,root)?;
	let h = crate::nm3_ms::input_of(root);
	let (cur, ptr) = (rd(ram,h+0x34)?,rd(ram,h+0x3c)?);
	if cur>>16 != 0x8f83 || ptr>>16 != 0x8f84 || rd(ram,h+0x38)? != 0x24020014 { return None; }
	let place = gp.wrapping_add(crate::nm2_pause::imm(ptr)).checked_sub(0x4c)?;
	if gp.wrapping_add(crate::nm2_pause::imm(cur)) != place+0x48 || !valid_place(ram,place) { return None; }
	Some(place)
}

fn valid_place(ram: &[u8], p: u32) -> bool {
	p >= 4 && (p as usize+80) <= ram.len() && rd(ram,p-4) == Some(u32::MAX)
}

impl Source {
	fn locate(ram: &[u8], root: u32) -> Option<Self> {
		let place = live_place(ram,root).or_else(||find_place(ram).filter(|&p|valid_place(ram,p) && !place_at(ram,p).is_empty()));
		let Some(place) = place else { crate::modern_open::note_fallback("missions", "place string not found"); return None };
		let bank = crate::menu_sites::text_bank(ram,root)
			.or_else(||find_text_anchor(ram,TEXT_RANGE).map(|p|text_table(ram,p)))?;
		let count = rd(ram,place+0x40)?;
		let list = rd(ram,place+0x4c)?;
		position(ram,place,count)?;
		if !(1..=MAX_ENTRIES).contains(&count) || list < 0x100000
			|| list as usize+count as usize*ENT as usize > ram.len() || flags(ram,list).is_none() { return None; }
		Some(Self { root, place, list, count, bank })
	}

	fn current(self, ram: &[u8], root: u32) -> bool {
		self.root == root && valid_place(ram,self.place) && rd(ram,self.place+0x40) == Some(self.count)
			&& rd(ram,self.place+0x4c) == Some(self.list)
			&& crate::menu_sites::text_bank(ram,root).is_none_or(|v| v == self.bank)
			&& rd(ram,self.bank.0+8) == Some(u32::MAX)
	}

	fn widgets(self, ram: &[u8]) -> Option<[u32;2]> {
		let comic = crate::menu_sites::origin(ram,self.root,0x15b68) + 0x15b68;
		let ui = crate::menu_sites::from_selector(ram,comic)?;
		let w = crate::menu_sites::widgets::<13>(ram,ui,0x160004)?;
		// On page teardown both ids can still point at the same removed
		// entry (quick 39). Never retain it across construction of the page.
		(w[0] != 0 && w[12] != 0 && w[0] != w[12]).then_some([w[0],w[12]])
	}
}

impl State {
	#[cfg(test)]
	fn refresh(&mut self, ram: &[u8], root: u32, field: u64) -> Option<()> {
		self.update(ram,root,field,None).map(|_|())
	}

	fn update(&mut self, ram: &[u8], root: u32, field: u64, input: Option<(u32,u16,Option<Req>)>) -> Option<(bool,bool)> {
		if crate::pause_root::draw::enabled() && empty::take(self, ram, root) { return Some((true, false)); }
		if !self.source.is_some_and(|s|s.current(ram,root)) {
			self.view = None;
			self.photo = Default::default();
			self.panorama = Default::default();
			if self.source.is_none() && self.lookup.is_some_and(|l|field >= l && field-l < 5) { return None; }
			self.source = Source::locate(ram,root);
			if self.source.is_none() { crate::modern_open::note_fallback("missions", "source not located (list / count / text bank)"); }
			self.lookup = Some(field);
		}
		let src = self.source.as_mut()?;
		let observed = position(ram,src.place,src.count)?;
		let data = ram.get(src.list as usize..src.list as usize+(src.count*ENT) as usize)?;
		let rebuild = self.view.is_none() || data != self.data;
		if rebuild {
			self.cursor = Default::default();
			self.warm = false;
		}
		let (selected,owned,moved) = self.cursor.select(ram,*src,field,observed,input);
		if rebuild {
			let f = read_rows(ram,src.list,src.place,Some(src.bank),src.count,selected,crate::sk_desc::Tables::read(ram,root))?;
			if f.missions.len() != src.count as usize { crate::modern_open::note_fallback("missions", "row count short"); return None; }
			self.view = Some(Arc::new(f));
			self.data.clear();
			self.data.extend_from_slice(data);
		}
		let view = self.view.as_mut()?;
		if view.selected != selected {
			select(ram,src.list,src.place,src.bank,selected,crate::sk_desc::Tables::read(ram,root),Arc::make_mut(view))?;
		}
		if view.place.is_empty() && observed == selected {
			let label = place_at(ram,src.place);
			if !label.is_empty() { Arc::make_mut(view).place = label; }
		}
		// A tab can already have its list while the image widgets are
		// being installed. Resolve the current pair until both are visible.
		let missing = view.photo.is_none() || view.panorama.is_none();
		if let Some(w) = (!self.warm || missing).then(||src.widgets(ram)).flatten() {
			if !self.warm { self.warm = art::warm(ram,w,src.list,src.count,selected); }
			if missing {
				let entry = src.list + ENT*selected as u32;
				let pair = art::Key::pair(ram,w,entry);
				let fetch = |i: usize, index: u32, widget: &mut crate::menu_sites::Photo| {
					pair.and_then(|p|art::get(p[i])).or_else(|| {
						if rd(ram,w[i]+0x48)? != index { return None; }
						widget.read(ram,w[i])
					})
				};
				if view.photo.is_none() {
					if let Some(img) = fetch(0,rd(ram,entry+12)?,&mut self.photo) {
						Arc::make_mut(view).photo = Some(img);
					}
				}
				if view.panorama.is_none() {
					if let Some(img) = fetch(1,view.planet.checked_add(1)?,&mut self.panorama) {
						Arc::make_mut(view).panorama = Some(img);
					}
				}
			}
		}
		Some((owned,moved))
	}
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FACTS: Mutex<Option<Arc<Facts>>> = Mutex::new(None);
static REQ: Mutex<Option<(u32, Req)>> = Mutex::new(None);
static SEQ: AtomicU32 = AtomicU32::new(0);
static RING: Mutex<Option<crate::pause_root::stack::Ring>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Game thread, per field from pause_root.rs `field`. True = this field's picture is the modern Missions page's.
pub fn field(ram: &[u8], field: u64, top: u32, root_h: u32, modern: bool, shut: bool, buttons: &mut u16) -> bool {
	let mut g = lock(&STATE);
	let st = g.get_or_insert_with(State::default);
	let on = modern && root_h != 0 && top != 0 && rd(ram, top + 4) == Some(root_h + MS_OFF);
	lock(&RING).get_or_insert_with(Default::default).put(field, on);
	if !on || rd(ram, top) != Some(1) {
		if st.was_up { *st = State::default(); }
		crate::nm3_ms::set_up(false);
		lock(&REQ).take();
		*lock(&FACTS) = None;
		return on;
	}
	if !st.was_up {
		st.was_up = true;
		st.eat = *buttons;
	}
	let unfiltered = *buttons;
	st.eat &= *buttons;
	*buttons &= !st.eat;
	// Use the original menu branches once, keeping the directional
	// input available if the active layout cannot be identified.
	use crate::nm3_ms::{self as nm, Act};
	let at = nm::input_of(root_h);
	let native = !shut && crate::nm3_hand::hooked(at) && nm::shape_ok(&|a| rd(ram, a).unwrap_or(0), at);
	nm::set_up(native);
	let req = lock(&REQ).take().filter(|(s, _)| *s != st.seq);
	if let Some((seq, _)) = req {
		st.seq = seq;
	}
	let input = native.then_some((top,*buttons,req.map(|v|v.1)));
	let update = st.update(ram,root_h,field,input);
	if crate::pause_root::draw::enabled() && update.is_none() {
		// A changing cursor, count or slot invalidates the previous selection.
		st.view = None;
		st.cursor = Default::default();
		st.prev = unfiltered;
		*buttons = unfiltered;
		nm::set_up(false);
		*lock(&FACTS) = None;
		return false;
	}
	if native {
		crate::nm1_hush::hold(2); // retail's bank sounds stay silent while the native page is up
		let edge = *buttons & !st.prev;
		st.prev = *buttons;
		crate::nm2_pause::hold_eat(*buttons & !cursor::MOVES);
		*buttons &= cursor::MOVES;
		if let Some((true,moved)) = update {
			*buttons = 0;
			if moved { crate::nm1_hush::tick(rac_engine::ui::UiSound::Move); }
		}
		let act = match req.map(|r| r.1) {
			Some(Req::Row(_) | Req::Scroll(_)) => None,
			Some(Req::Back) => Some(Act::Back),
			Some(Req::Tab(t)) => {
				crate::modern2_optlist::set_pending_tab(t);
				Some(Act::Back)
			}
			None if edge & 0x10 != 0 => Some(Act::Back),
			None if edge & 0xd00 != 0 => Some(Act::Close),
			None if edge & 0x2 != 0 => Some(Act::Next),
			None => None,
		};
		if let Some(a) = act.filter(|_| !nm::pending()) {
			crate::nm1_hush::tick(if a == Act::Next { rac_engine::ui::UiSound::Move } else { rac_engine::ui::UiSound::Back });
			nm::queue(a);
		}
	}
	// [b70 M1] A field the reader is not ready for (cursor between rows, widgets being built) keeps the last view of the same source.
	if update.is_none() { crate::modern_open::note_fallback("missions", "reader not ready (view held)"); }
	*lock(&FACTS) = if update.is_some() || st.source.is_some() { st.view.clone() } else { None };
	true
}

pub fn facts() -> Option<Arc<Facts>> {
	lock(&FACTS).clone()
}

pub fn picture(pic: u64) -> bool {
	lock(&RING).as_ref().and_then(|r| r.get(pic.wrapping_sub(1))).unwrap_or(false)
}

pub fn request(r: Req) {
	let seq = SEQ.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
	let mut pending = lock(&REQ);
	let r = match (*pending,r) {
		(Some((_, Req::Back | Req::Tab(_))), Req::Scroll(_)) => return,
		(Some((_,Req::Scroll(prev))), Req::Scroll(step)) => Req::Scroll(prev.saturating_add(step)),
		_ => r,
	};
	*pending = Some((seq,r));
}

#[cfg(test)]
#[path = "modern2_ms_tests.rs"]
mod tests;

/// Orbit reads the current objective when pause opens, before the mission tab owns a frame.
pub(crate) fn overview(ram:&[u8],root:u32)->Option<Arc<Facts>>{
    let place=live_place(ram,root)?;
    if !valid_place(ram,place){return None;}
    let count=rd(ram,place+0x40)?;
    let list=rd(ram,place+0x4c)?;
    let selected=position(ram,place,count)?;
    let bank=crate::menu_sites::text_bank(ram,root)?;
    let mut view=read_rows(ram,list,place,Some(bank),count,selected,crate::sk_desc::Tables::read(ram,root))?;
    let src=Source{root,place,list,count,bank};
    if let Some(w)=src.widgets(ram){
        let entry=list+ENT*selected as u32;
        let _=art::warm(ram,w,list,count,selected);
        if let Some(pair)=art::Key::pair(ram,w,entry){view.photo=art::get(pair[0]);view.panorama=art::get(pair[1]);}
    }
    Some(Arc::new(view))
}
