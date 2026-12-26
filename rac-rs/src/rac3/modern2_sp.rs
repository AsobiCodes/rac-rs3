//! Game-thread view of the retail list pages. The guest owns the list and
//! unlocks. Decode visible rows, scroll offset and descriptions together.
//! Skins can run with no stack record. Its active list is the signal.
use crate::pause_root::{rd, Drive};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use crate::sk_desc::{self, Tables};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
	#[default]
	Moves,
	Skills,
	Cinema,
	Movies,
	Skins,
	Cheats,
	Log,
}

pub const MOVES_OFF: u32 = 0x1_a7b8;
pub const SKILLS_OFF: u32 = 0x1_4160;
pub const CINEMA_OFF: u32 = 0x1_c088;
pub const MOVIES_OFF: u32 = 0x1_d168;
pub const CHEATS_OFF: u32 = 0xc50;
pub const LOG_OFF: u32 = 0x2_2d78;
/// The Special list page's handler offset (Skins has no record of its own: this one stays on top, inactive) [C p2_c1].
pub const SPECIAL_OFF: u32 = 0x1_33a8;
const WIDGET_FIXED: u32 = 0x23_3830;
const SCAN: (u32, u32) = (0x1d_0000, 0x30_0000);
const DESC_DELTA: u32 = 0x358;
const STRIDE: u32 = 0x44;
pub const ALL: [Kind; 7] = [Kind::Moves, Kind::Skills, Kind::Cinema, Kind::Movies, Kind::Cheats, Kind::Log, Kind::Skins]; // [b30 P2k] Skins on (stack top = the inactive Special record + the Skins widget up)

impl Kind {
	pub fn offset(self) -> u32 {
		match self {
			Kind::Moves => MOVES_OFF,
			Kind::Skills => SKILLS_OFF,
			Kind::Cinema => CINEMA_OFF,
			Kind::Movies => MOVIES_OFF,
			Kind::Cheats => CHEATS_OFF,
			Kind::Log => LOG_OFF,
			Kind::Skins => SPECIAL_OFF,
		}
	}
	/// The fixed list length (0: varies, the widget's own +4 word counts).
	pub fn total(self) -> u32 {
		match self {
			Kind::Moves => 14,
			Kind::Skills => 30,
			_ => 0,
		}
	}
	pub fn vis(self) -> u32 {
		match self {
			Kind::Moves => 6,
			Kind::Skills => 5,
			_ => 0,
		}
	}
	/// The root row's text id of the tab this page lives under (Help / Special) [C pause_root.rs].
	pub fn tab_id(self) -> u32 {
		if matches!(self, Kind::Moves | Kind::Log) { 0x106 } else { 0x522 }
	}
	/// Bytes between two entries of the names buffer (Cheats: name + requirement text).
	fn stride(self) -> u32 {
		if self == Kind::Cheats { 0x88 } else { STRIDE }
	}
	/// The guest handles confirmation, cost and availability.
	pub fn click_picks(self) -> bool {
		matches!(self, Kind::Cinema | Kind::Movies | Kind::Skins | Kind::Cheats) // [b159 P12b-2] + Cheats (row and footer)
	}
}

/// The page kind of the stack's top record `top` (None: another page). Skins: the Special list's record, inactive (checked by the caller).
pub fn kind_of(ram: &[u8], top: u32, root_h: u32) -> Option<Kind> {
	if root_h == 0 || top == 0 {
		return None;
	}
	let h = rd(ram, top + 4)?;
	ALL.into_iter().find(|k| h == crate::menu_sites::origin(ram, root_h, k.offset()) + k.offset() && (*k != Kind::Skins || rd(ram, top) == Some(0) && sk_desc::widget(ram, root_h).is_some_and(|p| skin_list(ram, p))))
}

fn skin_list(ram: &[u8], a: u32) -> bool {
	let w = |p| rd(ram, p).unwrap_or_default();
	(2..=10).contains(&w(a+4)) && w(a+8) == 1 && w(a+12) == 1 && w(a+16) == 0x1c
		&& is_ptr(w(a+0xa8)) && rd(ram, w(a+0xa8)).is_some_and(|v| v & 255 != 0)
}

/// Text of a game string: printable bytes; the PS2 button glyphs 0x10..0x13 as words; colour codes (0x0c / 0x08) dropped.
pub fn clean(bytes: &[u8]) -> String {
	let mut s = String::new();
	let mut it = bytes.iter().copied().take_while(|&b| b != 0);
	while let Some(b) = it.next() {
		match b {
			0x80 => s.extend(it.next().map(crate::l10n::accent)), // [b31 LA] accent pair of the PAL text bank
			0x20..=0x7e => s.push(b as char),
			0x10 => s.push_str("[Cross]"),
			0x11 => s.push_str("[Circle]"),
			0x12 => s.push_str("[Triangle]"),
			0x13 => s.push_str("[Square]"),
			0x18 | 0x19 => s.push_str(" stick"),
			0x14 => s.push_str("[L1]"),
			0x15 => s.push_str("[R1]"),
			0x16 => s.push_str("[L2]"),
			0x17 => s.push_str("[R2]"),
			0x1a..=0x1f => s.push_str("[button]"),
			_ => {}
		}
	}
	s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cstr(ram: &[u8], p: u32, cap: usize) -> Option<String> {
	if !is_ptr(p) { return None; }
	let p = p as usize;
	let bytes = ram.get(p..(p + cap).min(ram.len()))?;
	let s = clean(&crate::kbm_prompts::description(bytes,crate::kbm_prompts::keyboard()));
	(!s.is_empty()).then_some(s)
}

fn is_ptr(v: u32) -> bool {
	(0x10_0000..0x200_0000).contains(&v)
}

/// The list widget of `kind` (address of its +0 word). Moves / Skill Points: the exact shape; the others: the fixed address if it
/// looks like a list, else the first relaxed match (row < visible, 1..60 entries, a names buffer).
pub fn find_widget(ram: &[u8], kind: Kind) -> Option<u32> {
	if kind == Kind::Skins {
		return (SCAN.0..SCAN.1.min(ram.len() as u32).saturating_sub(0xb0)).step_by(4).find(|&a| skin_list(ram, a));
	}
	let w = |a: u32| rd(ram, a).unwrap_or(u32::MAX);
	if kind.total() == 0 {
		let ok = |a: u32| (kind != Kind::Cinema || !crate::orbit_c13::enabled() || w(a + 4) == 3) && (1..=60).contains(&w(a + 4)) && (1..=10).contains(&w(a + 8)) && w(a) < w(a + 8) && (1..=2).contains(&w(a + 0xc)) && is_ptr(w(a + 0xa8)) && cstr(ram, w(a + 0xa8), 0x40).is_some();
		return std::iter::once(WIDGET_FIXED).chain((SCAN.0..SCAN.1.min(ram.len() as u32).saturating_sub(0xb0)).step_by(4)).find(|&a| ok(a));
	}
	(SCAN.0..SCAN.1.min(ram.len() as u32).saturating_sub(0xb0)).step_by(4).find(|&a| {
		w(a + 4) == kind.total() && w(a + 8) == kind.vis() && w(a) < kind.vis() && w(a + 0xc) == 1 && w(a + 0x10) == 0x14 && is_ptr(w(a + 0xa8)) && cstr(ram, w(a + 0xa8), 0x40).is_some()
	})
}

/// The names buffer's entries (up to `n`; the Moves / Skill Points ones stop at the first empty one, the others keep blanks).
pub fn names_n(ram: &[u8], buf: u32, kind: Kind, n: u32) -> Vec<String> {
	if !is_ptr(buf) || n > 60 { return Vec::new(); }
	let b = buf;
	let one = |k: u32| cstr(ram, b + kind.stride() * k, 0x40);
	if kind.total() != 0 { (0..n).map_while(one).collect() } else { (0..n).map(|k| one(k).unwrap_or_default()).collect() }
}

pub fn names(ram: &[u8], buf: u32, kind: Kind) -> Vec<String> {
	names_n(ram, buf, kind, kind.total())
}

/// Moves: the address of the selected-name pointer word (its string is one of `names`, the word 0x358 on points at a long text).
pub fn find_pair(ram: &[u8], names: &[String]) -> Option<u32> {
	let w = |a: u32| rd(ram, a).unwrap_or(0);
	(SCAN.0..SCAN.1.min(ram.len() as u32).saturating_sub(DESC_DELTA + 4)).step_by(4).find(|&a| {
		is_ptr(w(a)) && is_ptr(w(a + DESC_DELTA)) && cstr(ram, w(a), 0x40).is_some_and(|n| names.contains(&n)) && cstr(ram, w(a + DESC_DELTA), 0x200).is_some_and(|d| d.len() > 20)
	})
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Facts {
	pub kind: Kind,
	pub(crate) pal_title: Option<String>,
	pub(crate) pal_unknown: Option<String>,
	/// The selected row (absolute: window row + scroll word).
	pub cur: usize,
	pub names: Vec<String>,
	pub desc: String,
	/// Skill Points: the retail "0 / 30 POINTS" line.
	pub points: String,
	/// Cheats requirements or Skill Points locations, one per row.
	pub extra: Vec<String>,
	pub(crate) pal_toggle: Option<String>,
	pub(crate) pal_cancel: Option<String>,
	/// Skill Points: the retail planet line of the selected point.
	pub planet: String,
	/// Skill Points: per row, the names buffer's flag word is 1 (every one at 0 points: the retail page shows "UNKNOWN" for the selected).
	pub locked: Vec<bool>,
	/// Selected suit directory entry and any outstanding titanium bolt price.
	pub model: Option<u16>,
    pub orbit_still: Option<u16>,
    pub(crate) pal_photo: Option<Arc<crate::icons::Img>>,
	pub price: Option<u32>,
	pub currency: String,
}

/// Facts from RAM given the widget `w` and (Moves) the pair word `pair`.
pub fn read(ram: &[u8], kind: Kind, w: u32, pair: u32) -> Option<Facts> {
	let win = rd(ram, w)? as usize;
	let (tot, vis) = (rd(ram, w + 4)?, rd(ram, w + 8)?);
	let n = if kind.total() != 0 { kind.total() } else { tot.min(60) };
	let buf = rd(ram, w + 0xa8).filter(|&p| is_ptr(p))?;
	let names = names_n(ram, buf, kind, n);
	if names.is_empty() {
		return None;
	}
	let top = if tot > vis && kind != Kind::Moves { rd(ram, w.wrapping_sub(4)).filter(|&t| t < tot).unwrap_or(0) as usize } else { 0 };
	let (cur, desc) = if kind == Kind::Moves && pair != 0 {
		let sel = cstr(ram, rd(ram, pair)?, 0x40).unwrap_or_default();
		(names.iter().position(|n| *n == sel).unwrap_or(win), cstr(ram, rd(ram, pair + DESC_DELTA)?, 0x300).unwrap_or_default())
	} else {
		((win + top).min(names.len() - 1), String::new())
	};
	let mut f = Facts { kind, cur, names, desc, ..Default::default() };
	match kind {
		Kind::Skills => f.locked = (0..n).map(|k| rd(ram, buf + STRIDE*k + 0x40) != Some(0)).collect(),
		Kind::Cheats => f.extra = (0..n).map(|k| cstr(ram, buf + 0x88 * k + 0x44, 0x40).unwrap_or_default()).collect(),
		Kind::Cinema => f.desc = rd(ram, 0x21_fe18).and_then(|p| cstr(ram, p, 0x300)).unwrap_or_default(),
		Kind::Log => f.desc = log_text(ram, &f.names[f.cur]),
		_ => {}
	}
	Some(f)
}

/// Keep one immutable view for the renderer. Compare the small live list
/// and its source records so a purchase or an unlock refreshes in place.
#[derive(Default)]
struct SpecialView {
	key: Option<(Kind, u32, u32, u32, u32, Tables, Option<u32>)>,
	rows: Vec<u8>,
	sources: [Vec<u8>; 3],
	facts: Option<Arc<Facts>>,
}

pub(crate) fn strict_view(ram:&[u8],root:u32,kind:Kind)->Option<Arc<Facts>> {
    if !matches!(kind,Kind::Cinema|Kind::Movies) {return None}
    let widget=find_widget(ram,kind)?;
    SpecialView::default().get(ram,root,kind,widget,0)
}

impl SpecialView {
	fn get(&mut self, ram: &[u8], root: u32, kind: Kind, w: u32, pair: u32) -> Option<Arc<Facts>> {
		if !matches!(kind, Kind::Skins | Kind::Skills) {
			let mut view=read(ram,kind,w,pair)?;
            if crate::orbit::enabled() && kind==Kind::Log{
                if let Some((a,n))=crate::menu_sites::text_bank(ram,root){
                    let selected=view.names.get(view.cur).map(String::as_str).unwrap_or("");
                    let words=format!("{selected} {}",view.desc);
                    view.model=[(0x19,0x25f),(0x1b,rac_engine::ui::orbit::exhibits::MAP),
                        (0x4e,0x1adf),(0xb8,0x18be),(0xaa8,0x1864),(0x431,rac_engine::ui::orbit::exhibits::PAD)]
                        .into_iter().find_map(|(id,model)|{
                            let title=crate::pause_root::text(ram,a,n,id)?;
                            (!title.is_empty() && words.contains(&title)).then_some(model)
                        });
                }
            }
            if crate::orbit::enabled() && matches!(kind,Kind::Cinema|Kind::Movies){
                if let Some((a,n))=crate::menu_sites::text_bank(ram,root){
                    let selected=view.names.get(view.cur).map(String::as_str).unwrap_or("");
                    // The translated title, not a row number in a filtered unlock list, identifies an FMV.
                    const MOVIES:[u16;17]=[0,1,2,3,4,5,8,9,10,11,12,13,14,15,16,18,19];
                    view.orbit_still=MOVIES.into_iter().enumerate().find_map(|(j,slot)|{
                        let text=crate::pause_root::text(ram,a,n,0xe8a+j as u32)?;
                        (text.trim()==selected.trim() && !selected.is_empty()).then_some(crate::orbit::film::BASE+slot)
                    });
                }
            }
            return Some(Arc::new(view));
		}
		let Some(t) = Tables::read(ram, root) else {
			self.key = None;
			return read(ram, kind, w, pair).map(Arc::new);
		};
		let buf = rd(ram, w+0xa8).filter(|&p| is_ptr(p))?;
		let n = rd(ram, w+4)?;
		if !(1..=30).contains(&n) || (kind == Kind::Skills && n != 30) { return None; }
		let key = (kind, w, buf, rd(ram, w)?, rd(ram, w-4)?, t, crate::modern2_vendor::armor_shop::equipped_tier(ram));
		let list = ram.get(buf as usize..(buf+n*STRIDE) as usize)?;
		let sources = t.sources(ram, buf, kind)?;
		if self.key != Some(key) || self.rows != list || sources != self.sources.each_ref().map(Vec::as_slice) {
			let mut f = read(ram, kind, w, pair)?;
			t.fill(ram, buf, &mut f);
			self.key = Some(key);
			self.rows.clear();
			self.rows.extend_from_slice(list);
			for (dst, src) in self.sources.iter_mut().zip(sources) {
				dst.clear();
				dst.extend_from_slice(src);
			}
			self.facts = Some(Arc::new(f));
		}
		self.facts.clone()
	}
}

pub fn log_text(ram: &[u8], name: &str) -> String {
	let key: String = name.chars().take(18).collect();
	if key.is_empty() {
		return String::new();
	}
	(0x21_f000u32..0x22_2000)
		.step_by(4)
		.filter_map(|a| rd(ram, a).filter(|&p| is_ptr(p)).and_then(|p| cstr(ram, p, 0x300)))
		.find(|t| t.starts_with(&key) && t.len() > name.len())
		.unwrap_or_else(|| name.to_string())
}

/// The "n / 30 POINTS" line (ASCII in the page's data). [b31 LA] By shape, not by the word: "n <short word> 30 <words>" at the start of
/// a string ("0 / 30 POINTS", German "0 von 30 Stil-Punkten" [C cold German run la_ds2]).
pub(crate) fn points_at(ram: &[u8], p: u32) -> String {
	let Some(m) = ram.get(p as usize..p as usize+64) else { return String::new() };
	let shaped = |s: &[u8]| -> bool {
		let mut it = s.split(|&c| c == b' ');
		let num = it.next().is_some_and(|t| !t.is_empty() && t.iter().all(u8::is_ascii_digit));
		let sep = it.next().is_some_and(|t| (1..=4).contains(&t.len()) && t.iter().all(|c| c.is_ascii_alphabetic() || *c == b'/'));
		num && sep && it.next() == Some(b"30") && it.next().is_some_and(|t| !t.is_empty())
	};
	let end = m.iter().position(|&b| b == 0).unwrap_or(0);
	if shaped(&m[..end]) { clean(&m[..end]) } else { String::new() }
}

/// [b28 P2j] Find-out probe of the stack top (env `RAC3_SP_PROBE`): record, handler offset from the root's, active word; on change.
fn probe_top(ram: &[u8], field: u64, top: u32, root_h: u32) {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	static LAST: Mutex<(u32, u32, u32)> = Mutex::new((0, 0, 0));
	if !*ON.get_or_init(|| std::env::var_os("RAC3_SP_PROBE").is_some()) {
		return;
	}
	let v = (top, rd(ram, top + 4).unwrap_or(0).wrapping_sub(root_h), rd(ram, top).unwrap_or(9));
	let mut l = lock(&LAST);
	if *l != v {
		eprintln!("sp: field {field} top {:#x} off {:#x} act {}", v.0, v.1, v.2);
		*l = v;
	}
}

/// [b28 P2j] Find-out probe (env `RAC3_SP_PROBE`, default off): logs the widget's words and the planet pointer word when they change.
fn probe(ram: &[u8], field: u64, w: u32) {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	static LAST: Mutex<Vec<u32>> = Mutex::new(Vec::new());
	if w == 0 || !*ON.get_or_init(|| std::env::var_os("RAC3_SP_PROBE").is_some()) {
		return;
	}
	let mut v: Vec<u32> = Vec::new();
	for (lo, hi) in [(0x22_0800u32, 0x22_1000u32), (0x23_3000, 0x23_4000)] {
		v.extend((lo..hi).step_by(4).map(|a| rd(ram, a).unwrap_or(0)).map(|x| if x < 0x100 { x } else { 0xffff }));
	}
	let mut last = lock(&LAST);
	if last.len() == v.len() {
		let at = |i: usize| if i < 0x200 { 0x22_0800 + 4 * i as u32 } else { 0x23_3000 + 4 * (i as u32 - 0x200) };
		let d: Vec<String> = (0..v.len()).filter(|&i| v[i] != last[i]).map(|i| format!("{:x}:{}->{}", at(i), last[i], v[i])).collect();
		if !d.is_empty() {
			eprintln!("sp: field {field} {}", d.join(" "));
		}
	}
	*last = v;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
	Row(usize),
	/// Walk to the row and press Cross only on pages with a select action.
	Pick(usize),
	Back,
	/// Back out to the root and go to this root tab.
	Tab(usize),
}

#[derive(Default)]
struct State {
	view: SpecialView,
	widget: u32,
	pair: u32,
	scan: Option<u64>,
	drive: Drive,
	seq: u32,
	was_up: bool,
	eat: u16,
	/// A tab click: the root tab to go to, and the field it was asked at.
	tab: Option<(usize, u64)>,
	/// [b37 NM5] the last field's buttons (native edges).
	prev: u16,
	/// [b159 P12b-2] A mouse pick on a native page: the row, and the field it was asked at. The press follows when the cursor is on it.
	pick: Option<(u32, u64)>,
}

/// [b159 P12b-2] Fields a pick waits for the cursor (the hand sets it in the next one).
const PICK_WAIT: u64 = 10;

/// What a waiting pick does this field: (press Cross now, still waiting). Pure.
fn pick_step((row, at): (u32, u64), field: u64, cur: u32) -> (bool, bool) {
	let ripe = field > at && cur == row;
	(ripe, !ripe && field >= at && field < at + PICK_WAIT)
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FACTS: Mutex<Option<Arc<Facts>>> = Mutex::new(None);
static REQ: Mutex<Option<(u32, Req)>> = Mutex::new(None);
static SEQ: AtomicU32 = AtomicU32::new(0);
static RING: Mutex<Option<crate::pause_root::stack::Ring>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Game thread, per field from pause_root.rs `field`: `top` = the pause stack's top page record. True = the picture is this page's.
pub fn field(ram: &[u8], field: u64, top: u32, root_h: u32, modern: bool, shut: bool, buttons: &mut u16) -> bool {
	// [b30 P2k] The in-world message box (p2k_box.rs) has its own picture flag; it does not make the pause root owned.
	crate::p2k_box::field(ram, field, modern, shut, buttons);
	field_pages(ram, field, top, root_h, modern, shut, buttons)
}

fn field_pages(ram: &[u8], field: u64, top: u32, root_h: u32, modern: bool, shut: bool, buttons: &mut u16) -> bool {
	let mut g = lock(&STATE);
	let st = g.get_or_insert_with(State::default);
	// [b30 P2k] Skins has no pause-stack record (top is 0 while it is up, dumps s1 / s1b vs s2 / s3): the Skins widget itself is the signal.
	let direct = if modern { sk_desc::widget(ram, root_h) } else { None };
	let kind = if modern {
		kind_of(ram, top, root_h)
			.filter(|k| *k != Kind::Cinema || !crate::orbit_c13::enabled() || crate::orbit_c13::cinema_enabled())
			.or_else(|| direct.filter(|&w| skin_list(ram, w)).map(|_| Kind::Skins))
	} else { None };
	lock(&RING).get_or_insert_with(Default::default).put(field, kind.is_some());
	probe_top(ram, field, top, root_h);
	let Some(kind) = kind.filter(|k| *k == Kind::Skins || rd(ram, top) == Some(1)) else {
		// A tab click backs out page by page until the root is on top; the root then takes the tab (pause_root.rs).
		let tab = st.tab.filter(|(_, at)| field < at + 150 && rd(ram, top + 4) != Some(root_h));
		if let Some((t, _)) = tab {
			crate::modern2_optlist::set_pending_tab(t);
			// [b37 NM5] a native sub page backed out by its own code: the Help / Special list takes the next Back natively too
			// (modern2_help.rs `chain_back`); the old Triangle pulse only where no sub page hand exists.
			if !NATIVE_TAB.load(Ordering::Relaxed) && !shut && field % 4 < 2 && rd(ram, top).is_some() {
				*buttons |= crate::pause_root::TRIANGLE;
			}
		} else {
			NATIVE_TAB.store(false, Ordering::Relaxed);
		}
		crate::nm5_sp::set_up(0);
		*st = State { widget: st.widget, pair: st.pair, scan: st.scan, tab, ..Default::default() };
		lock(&REQ).take();
		*lock(&FACTS) = None;
		return kind.is_some();
	};
	if let Some(w) = direct.filter(|_| matches!(kind, Kind::Skins | Kind::Skills)) {
		st.widget = w;
		st.pair = 0;
	}
	let valid = st.widget != 0 && (kind != Kind::Cinema || !crate::orbit_c13::enabled()
		|| rd(ram, st.widget + 4) == Some(3)) && if kind.total() != 0 { rd(ram, st.widget + 4) == Some(kind.total()) && rd(ram, st.widget + 8) == Some(kind.vis()) } else { rd(ram, st.widget + 8).is_some_and(|v| (1..=10).contains(&v)) && rd(ram, st.widget + 4).is_some_and(|t| (1..=60).contains(&t)) };
	if !valid && st.scan.is_none_or(|l| field < l || field >= l + 5) {
		st.scan = Some(field);
		st.widget = find_widget(ram, kind).unwrap_or(0);
		st.pair = 0;
	}
	if kind == Kind::Moves && st.widget != 0 && st.pair != 0 && cstr(ram, rd(ram, st.pair).unwrap_or(0), 0x40).is_none() {
		st.pair = 0;
	}
	if kind == Kind::Moves && st.widget != 0 && st.pair == 0 && st.scan.is_none_or(|l| field != l) {
		let n = names(ram, rd(ram, st.widget + 0xa8).unwrap_or(0), kind);
		st.pair = find_pair(ram, &n).unwrap_or(0);
	}
	if !st.was_up {
		st.was_up = true;
		st.eat = *buttons;
	}
	st.eat &= *buttons;
	*buttons &= !st.eat;
	let facts = (st.widget != 0).then(|| st.view.get(ram, root_h, kind, st.widget, st.pair)).flatten()
		.and_then(|mut f| {
			if crate::orbit_c13::enabled() && !matches!(kind, Kind::Log | Kind::Moves) {
				crate::orbit_c13::child(ram, root_h, Arc::make_mut(&mut f))?;
			}
			Some(f)
		});
	if facts.as_ref().is_some_and(|f| f.model.is_some()) { crate::modern2_vendor_page::armor_pose(ram); }
	probe(ram, field, st.widget);
	if native_input(ram, st, field, root_h, kind, facts.as_deref(), shut, buttons) {
		*lock(&FACTS) = facts;
		return true;
	}
	if let Some((seq, r)) = lock(&REQ).take().filter(|(s, _)| *s != st.seq) {
		st.seq = seq;
		match r {
			Req::Row(i) => st.drive.request(Some(i), false, false),
			Req::Pick(i) => st.drive.request(Some(i), kind.click_picks(), false),
			Req::Back => st.drive.request(None, false, true),
			Req::Tab(t) => {
				st.tab = Some((t, field));
				st.drive.request(None, false, true);
			}
		}
	}
	if !shut {
		let (cur, n) = facts.as_ref().map_or((0, 1), |f| (f.cur, f.names.len()));
		*buttons |= st.drive.step(cur, n);
	}
	*lock(&FACTS) = facts;
	true
}

static NATIVE_TAB: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CHAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// [b37 NM5] A tab click on a native sub page went out by the page's own Back: the list page under it backs out natively too (once).
pub fn chain_back() -> bool {
	CHAIN.swap(false, Ordering::Relaxed)
}

/// [b37 NM5] The page's input while its INPUT handler carries the nm5_sp hand: own cursor (one tick per move) on retail's widget,
/// Back by the page's own branch; the page's pad bits are eaten except `nm5_sp::pass` (not decoded: the player's own presses). False:
/// not hooked (Skins / a level whose code differs): the old path runs.
#[allow(clippy::too_many_arguments)]
fn native_input(ram: &[u8], st: &mut State, field: u64, root_h: u32, kind: Kind, f: Option<&Facts>, shut: bool, buttons: &mut u16) -> bool {
	use crate::nm5_sp::{self as nm, Act};
	use rac_engine::ui::UiSound;
	let h = nm::input_of(kind, crate::menu_sites::origin(ram, root_h, kind.offset()));
	let Some(sp) = nm::hooked(h).filter(|_| !shut) else {
		nm::set_up(0);
		return false;
	};
	nm::set_up(h);
	let req = lock(&REQ).take().filter(|(s, _)| *s != st.seq);
	if let Some((seq, _)) = req {
		st.seq = seq;
	}
	crate::nm1_hush::hold(2);
	let pass = nm::pass(kind, &sp);
	let raw = *buttons & !st.prev;
	let edge = raw & !pass;
	st.prev = *buttons;
	crate::nm2_pause::hold_eat(*buttons & !pass);
	*buttons &= pass;
	let n = f.map_or(0, |f| f.names.len() as u32);
	let w = nm::widget();
	let cur = if w == 0 { f.map_or(0, |f| f.cur as u32) } else { rd(ram, w + 4).unwrap_or(0) + rd(ram, w + 8).unwrap_or(0) };
	let back = sp.back_f != 0;
	// [b159 P12b-2] A click: the cursor first (hovering mostly moved it already), then ONE Cross press for retail's own code, which
	// plays the movie / switches the cheat. Any other request takes the pick back.
	if let Some((_, r)) = req {
		st.pick = match r {
			Req::Pick(i) if kind.click_picks() && pass & 0x40 != 0 && (i as u32) < n => Some((i as u32, field)),
			_ => None,
		};
	}
	if let Some(p) = st.pick {
		let (press, wait) = pick_step(p, field, cur);
		if press {
			*buttons |= 0x40;
			crate::nm1_hush::tick(UiSound::Select);
		}
		if !wait {
			st.pick = None;
		}
	}
	let act = match req.map(|r| r.1) {
		Some(Req::Row(i) | Req::Pick(i)) => Some(Act::Cursor(i as u32)).filter(|_| i as u32 != cur && (i as u32) < n),
		Some(Req::Back) if back => Some(Act::Back),
		Some(Req::Tab(t)) if back => {
			st.tab = Some((t, field));
			NATIVE_TAB.store(true, Ordering::Relaxed);
			CHAIN.store(true, Ordering::Relaxed);
			crate::modern2_optlist::set_pending_tab(t);
			Some(Act::Back)
		}
		None if back && edge & sp.back_mask as u16 != 0 => Some(Act::Back),
		None if edge & 0x1000 != 0 && cur > 0 => Some(Act::Cursor(cur - 1)),
		None if edge & 0x4000 != 0 && cur + 1 < n => Some(Act::Cursor(cur + 1)),
		_ => None,
	};
	if raw & pass & 0x40 != 0 {
		crate::nm1_hush::tick(UiSound::Select); // the player's own Cross (not decoded) reaches retail; its sound is hushed
	}
	if let Some(a) = act {
		crate::nm1_hush::tick(if a == Act::Back { UiSound::Back } else { UiSound::Move });
		nm::queue(h, a);
	}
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
	crate::pause_root::post(&mut lock(&REQ), seq, r, |r| matches!(r, Req::Row(_)));
}

#[cfg(test)]
#[test]
fn a_pick_presses_once_the_cursor_is_there() {
	assert_eq!(pick_step((3, 100), 100, 3), (false, true), "the field of the click: the cursor first");
	assert_eq!(pick_step((3, 100), 101, 2), (false, true));
	assert_eq!(pick_step((3, 100), 102, 3), (true, false), "one press");
	assert_eq!(pick_step((3, 100), 110, 2), (false, false), "given up");
}

#[cfg(test)]
#[path = "modern2_sp_tests.rs"]
mod tests;
