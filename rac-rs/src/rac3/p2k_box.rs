//! [PC] [b30 P2k] R&C3's in-world message boxes (retail's generic dialog: "Save failed! Please check Memory Card (PS2) ...",
//! Continue / Yes / No prompts) in the Modern 2.0 card-box look (R&C2 modern_card_box.rs), plus the held-button guard of the box.
//! Facts [C dumps ./p2kdump a / b / c of states_l12_2600 in a new player folder: the autosave fails, the box shows]:
//! - word 0x1ea440 is 1 while the box is up and 0 after Cross closed it (run p2_k12e: Space = Cross at 440);
//! - the dialog function's stack frame (top of RAM) holds pointers into the text bank: the message (0x1fff8f0, a string with 0x01 0x01 as the
//!   blank-line separator) and the button label (0x1fff8c0: glyph byte 0x10 Cross / 0x11 Circle / 0x12 Triangle, a space, the word).
//!   After the box closes both words are overwritten (0x1fffa60 / 0x1cd014).
//! The game keeps running the retail box: the pad goes through to it (Cross closes it as ever), a click on a modern button presses the
//! same pad bit for a few fields. Held-button guard: a button held when the box appears is taken away from the game until released.
//! Nothing is written to game RAM. Original / Classic: nothing (the caller passes `modern`).
use crate::host_screens::{device_frame, look};
use crate::pause_root::rd;
use rac_engine::ui::keycaps::{self, Cap};
use rac_engine::ui::kit::page::{Dialog, DialogButton, PageLayout, PageHit, PageScreen};
use rac_engine::ui::kit::{page_draw, Scale};
use rac_engine::ui::font::FontMeasure;
use rac_engine::ui::prim::Symbol;
use rac_engine::viewer::targets::{RETAIL_HD_TEX, RETAIL_OV_TEX};
use rac_engine::viewer::Gpu;
use std::sync::Mutex;
use winit::event::{ElementState, MouseButton, WindowEvent};

const FLAG: u32 = 0x1e_a440;
const STACK: (u32, u32) = (0x1ff_e000, 0x200_0000);
const BANK: (u32, u32) = (0x180_0000, 0x1c0_0000);
const PRESS_FIELDS: u32 = 4;
mod orbit_message;
pub(crate) mod orbit_continue;

/// What the box shows: the message lines ("" = a blank line) and the buttons (pad bit, label).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Facts {
	pub lines: Vec<String>,
	pub buttons: Vec<(u16, String)>,
}

fn bytes(ram: &[u8], p: u32) -> Option<&[u8]> {
	let p = (p & 0x1ff_ffff) as usize;
	let s = ram.get(p..(p + 0x300).min(ram.len()))?;
	Some(&s[..s.iter().position(|&b| b == 0).unwrap_or(s.len())])
}

/// A label: a button glyph, a space, a word. Pad bit and text.
fn label(ram: &[u8], p: u32) -> Option<(u16, String)> {
	label_bytes(bytes(ram, p)?)
}

fn label_bytes(b: &[u8]) -> Option<(u16, String)> {
	let bit = match *b.first()? {
		0x10 => 0x40,
		0x11 => 0x20,
		0x12 => 0x10,
		_ => return None,
	};
	let t = crate::l10n::text(&b[1..]).trim().to_string();
	(!t.is_empty() && b[1..].iter().all(|&c| (0x20..0x7f).contains(&c) || c >= 0x80 || (c < 0x40 && b.contains(&0x80)))).then_some((bit, t))
}

/// The message: printable text; 0x01 runs split it into lines with a blank one between two texts.
fn message(ram: &[u8], p: u32) -> Option<Vec<String>> {
	let b = bytes(ram, p)?;
    if let Some(copy)=crate::pc_save::copy(b) {return Some(vec![copy]);}
	if b.len() < 12 || !b.iter().all(|&c| (0x20..0x7f).contains(&c) || c == 1 || c >= 0x80 || (c < 0x40 && b.contains(&0x80))) || b[0] < 0x20 {
		return None;
	}
	let mut out = Vec::new();
	for (i, part) in b.split(|&c| c == 1).enumerate() {
		if part.is_empty() {
			if i > 0 && out.last().is_some_and(|l: &String| !l.is_empty()) {
				out.push(String::new());
			}
			continue;
		}
		out.push(crate::l10n::text(part).trim().to_string());
	}
	while out.last().is_some_and(|l| l.is_empty()) {
		out.pop();
	}
	Some(out)
}

/// The box of this field: None while the flag is 0 or the stack frame has no message.
pub fn parse(ram: &[u8]) -> Option<Facts> {
	// [UI-M] The switch at FLAG in level 12 moves with each PAL overlay.
	let flag = crate::pause_root::draw::dialog_flag(ram).unwrap_or(FLAG);
	if rd(ram, flag)? != 1 {
		return None;
	}
	let mut f = Facts::default();
	let mut msg = None;
	let gated = crate::pause_root::draw::enabled();
	let live = if gated {
		let (base, n) = crate::orbit_passage::bank(ram)?;
		Some((0..n).filter_map(|i| rd(ram, base + i * 16))
			.filter(|p| (0x100000..0x2000000).contains(p))
			.collect::<std::collections::HashSet<_>>())
	} else { None };
	for a in (STACK.0..STACK.1).step_by(4) {
		let Some(p) = rd(ram, a) else { continue };
		let pooled = gated.then(|| crate::kbm_prompts::prompt_original(ram, p)).flatten();
		if pooled.is_none() && !live.as_ref().map_or_else(|| (BANK.0..BANK.1).contains(&p), |set| set.contains(&p)) {
			continue;
		}
		if let Some(l) = pooled.map_or_else(|| label(ram, p), label_bytes) {
			// PAL case 1 passes at most two captions. A third distinct
			// label in this stack range makes the match ambiguous.
			if f.buttons.len() == 2 && !f.buttons.contains(&l) && crate::pause_root::draw::enabled() {
				return None;
			}
			if f.buttons.len() < 3 && !f.buttons.contains(&l) {
				f.buttons.push(l);
			}
		} else if msg.is_none() && pooled.is_none() {
			msg = message(ram, p);
		}
	}
	f.lines = msg?;
	(!f.buttons.is_empty()).then_some(f)
}

#[derive(Default)]
struct State {
	up: bool,
	eat: u16,
	seq: u32,
	press: Option<(u16, u32)>,
	/// [0.6.2 J] A back key the box took, until it is released: it must not open the pause menu once the box is gone.
	after: u16,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FACTS: Mutex<Option<Facts>> = Mutex::new(None);
static REQ: Mutex<Option<(u32, u16)>> = Mutex::new(None);
static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static RING: Mutex<Option<crate::pause_root::stack::Ring>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Game thread, once per field (modern2_sp::field). True = this field's picture is the box's.
pub fn field(ram: &[u8], field: u64, modern: bool, shut: bool, buttons: &mut u16) -> bool {
	let mut g = lock(&STATE);
	let st = g.get_or_insert_with(State::default);
	let f = if modern { orbit_continue::capture(ram, field, orbit_message::read(ram).or_else(|| parse(ram))) } else { None };
	if std::env::var_os("RAC3_LOG").is_some() && field % 50 == 0 {
		// [UI-M] Log the same live switch that parse checked.
		let flag = crate::pause_root::draw::dialog_flag(ram).unwrap_or(FLAG);
		eprintln!("rac3: p2k box: field {field} modern {modern} flag {:?} parsed {}", rd(ram, flag), f.is_some());
	}
	lock(&RING).get_or_insert_with(Default::default).put(field, f.is_some());
	let Some(f) = f else {
		*st = State { after: st.after & *buttons, ..State::default() };
		*buttons &= !st.after;
		lock(&REQ).take();
		*lock(&FACTS) = None;
		return false;
	};
	// Two PAL questions can share switch 1. Never carry a mouse pulse, queued
	// reply or a held confirm over the boundary to a different question.
	if st.up && crate::pause_root::draw::enabled() && lock(&FACTS).as_ref() != Some(&f) {
		*st = State::default();
		lock(&REQ).take();
	}
	if !st.up {
		st.up = true;
		st.eat = *buttons; // held-button guard: what is down when the box appears gives nothing until released
	}
	st.eat &= *buttons;
	*buttons &= !st.eat;
	*buttons = back(&f, *buttons, &mut st.after);
	if let Some((seq, bit)) = lock(&REQ).take().filter(|(s, _)| *s != st.seq) {
		st.seq = seq;
		if !shut {
			st.press = Some((bit, PRESS_FIELDS));
		}
	}
	if let Some((bit, n)) = st.press {
		*buttons |= bit;
		st.press = (n > 1).then_some((bit, n - 1));
	}
	*lock(&FACTS) = Some(f);
	true
}

const BACK: u16 = 0x10 | 0x800;

/// [0.6.2 J] No box holds the player: Triangle and Start (Esc in play) give the answer that is not Cross, or Cross where it is the only one.
fn back(f: &Facts, buttons: u16, took: &mut u16) -> u16 {
	let out = f.buttons.iter().rev().map(|b| b.0).find(|&b| b != 0x40).unwrap_or(0x40);
	let held = buttons & BACK & !out;
	*took |= held;
	if held == 0 { buttons } else { buttons & !held | out }
}

pub fn picture(pic: u64) -> bool {
	if crate::pause_root::draw::enabled() { return orbit_continue::has_picture(pic); }
	lock(&RING).as_ref().and_then(|r| r.get(pic.wrapping_sub(1))).unwrap_or(false)
}

pub(crate) fn release_picture(field: u64) {
    orbit_continue::release(field.wrapping_add(1));
	if let Some(r) = lock(&RING).as_mut() { r.put(field, false); }
}

fn request(bit: u16) {
	let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed).wrapping_add(1);
	*lock(&REQ) = Some((seq, bit));
}

/// The kit dialog for the facts.
pub fn dialog(f: &Facts) -> Dialog {
	let b = |(bit, t): &(u16, String)| {
		let (symbol, cap) = match *bit {
			0x40 => (Symbol::Cross, Cap::Enter),
			0x20 => (Symbol::Circle, Cap::Esc),
			_ => (Symbol::Triangle, Cap::Esc),
		};
		DialogButton { symbol, key: keycaps::name(cap).to_string(), text: t.clone() }
	};
	Dialog { lines: f.lines.clone(), buttons: f.buttons.iter().map(b).collect() }
}

pub(crate) fn physical_buttons(d: &mut Dialog, bits: &[u16]) {
	for (b, &bit) in d.buttons.iter_mut().zip(bits) {
		b.symbol = crate::kbm_prompts::physical_symbol(b.symbol);
		b.key = crate::kbm_prompts::response_key(bit);
	}
}

struct Shown {
	screen: PageScreen,
	layout: PageLayout,
	win: (u32, u32),
	bits: Vec<u16>,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

/// Window thread: draws the box when picture `pic` is its (true = the frame is the box's).
pub fn page(g: &mut Gpu, pic: u64) -> bool {
	if !picture(pic) || !crate::modern2_style::style().modern() {
		*lock(&SHOWN) = None;
		return false;
	}
	let captured = if crate::orbit::enabled() && crate::pause_root::draw::enabled() {
        orbit_continue::picture(pic)
    } else { lock(&FACTS).clone().map(|f| (f, None)) };
    let Some((f, tag)) = captured else {
		*lock(&SHOWN) = None;
		return true;
	};
	g.hud.retain(|q| q.tex != RETAIL_OV_TEX && q.tex != RETAIL_HD_TEX);
	device_frame();
	let l = look();
	let mut d = dialog(&f);
	if crate::pause_root::draw::enabled() {
		physical_buttons(&mut d, &f.buttons.iter().map(|b| b.0).collect::<Vec<_>>());
	}
	let screen = PageScreen { dialog: Some(d), device: l.device, glyphs: l.glyphs, ..Default::default() };
	let (layout, mut prims) = page_draw::frame(&screen, &FontMeasure);
    if let (Some(kind),Some(d))=(tag,layout.dialog.as_ref()) {
        orbit_continue::decorate(&mut prims,d.rect,pic,kind);
    }
	g.ui_gpu.set_scene(prims);
	*lock(&SHOWN) = Some(Shown { screen, layout, win: g.win_size(), bits: f.buttons.iter().map(|b| b.0).collect() });
	true
}

/// Window events while the box is up: a click on a button presses its pad bit; every click is the box's.
pub fn event(ui_pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	let g = lock(&SHOWN);
	let Some(s) = g.as_ref() else { return false };
	if let WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } = event {
		let Some((x, y)) = ui_pos else { return true };
		let (dx, dy) = Scale::fit(s.win.0, s.win.1).to_design(x, y);
		if *button == MouseButton::Left {
			if let PageHit::Button(i) = s.layout.hit(&s.screen, dx, dy) {
				s.bits.get(i).into_iter().for_each(|&b| request(b));
			}
		}
		return true;
	}
	false
}

/// Game thread: a box waits for its answer (the last field's).
pub fn up() -> bool {
	lock(&FACTS).is_some()
}

pub fn shown() -> bool {
	lock(&SHOWN).is_some()
}

#[cfg(test)]
mod tests {
	use super::*;

	fn put(ram: &mut [u8], a: usize, s: &[u8]) {
		ram[a..a + s.len()].copy_from_slice(s);
		ram[a + s.len()] = 0;
	}

	fn ram(flag: u32) -> Vec<u8> {
		let mut r = vec![0u8; 0x200_0000];
		put(&mut r, 0x1a5_0000, b"Save failed!  Please check Memory Card (PS2).\x01\x01Auto-save has been disabled.");
		put(&mut r, 0x1a7_0000, b"\x10 Continue");
		r[0x1ff_f8f0..0x1ff_f8f4].copy_from_slice(&0x1a5_0000u32.to_le_bytes());
		r[0x1ff_f8c0..0x1ff_f8c4].copy_from_slice(&0x1a7_0000u32.to_le_bytes());
		r[FLAG as usize..FLAG as usize + 4].copy_from_slice(&flag.to_le_bytes());
		r
	}

	#[test]
	fn reads_the_message_and_the_label() {
		let f = parse(&ram(1)).expect("box");
		assert_eq!(f.lines, vec!["Save failed!  Please check Memory Card (PS2).", "", "Auto-save has been disabled."]);
		assert_eq!(f.buttons, vec![(0x40, "Continue".to_string())]);
	}


	#[test]
	fn a_german_message_with_accent_pairs_is_a_box() {
		let mut r = ram(1);
		put(&mut r, 0x1a5_0000, b"Speichern fehlgeschlagen!\x01\x01Pr\x80\x36fe die Memory Card (PS2).");
		put(&mut r, 0x1a7_0000, b"\x10 Zur\x80\x36ck");
		let f = parse(&r).expect("box");
		assert_eq!(f.lines, vec!["Speichern fehlgeschlagen!", "", "Pr\u{fc}fe die Memory Card (PS2)."]);
		assert_eq!(f.buttons, vec![(0x40, "Zur\u{fc}ck".to_string())]);
	}
	#[test]
	fn a_back_key_always_answers() {
		let f = |b: &[u16]| Facts { lines: vec![], buttons: b.iter().map(|&b| (b, String::new())).collect() };
		let mut took = 0;
		assert_eq!((back(&f(&[0x40]), 0x800, &mut took), took), (0x40, 0x800));
		assert_eq!(back(&f(&[0x40, 0x10]), 0x800, &mut took), 0x10);
		assert_eq!(back(&f(&[0x40, 0x20]), 0x10, &mut took), 0x20);
		assert_eq!(back(&f(&[0x40, 0x10]), 0x40, &mut took), 0x40);
	}

	#[test]
	fn flag_off_is_no_box() {
		assert!(parse(&ram(0)).is_none());
	}

	#[test]
	fn a_held_button_is_taken_until_released() {
		let r = ram(1);
		let mut b = 0x40u16;
		assert!(field(&r, 1, true, false, &mut b));
		assert_eq!(b, 0, "Cross was held when the box came up");
		let mut b = 0x40u16;
		field(&r, 2, true, false, &mut b);
		assert_eq!(b, 0);
		let mut b = 0u16;
		field(&r, 3, true, false, &mut b);
		let mut b = 0x40u16;
		field(&r, 4, true, false, &mut b);
		assert_eq!(b, 0x40, "released, then pressed again: counts");
		let mut b = 0x40u16;
		assert!(!field(&r, 5, false, false, &mut b), "Classic: nothing");
		assert_eq!(b, 0x40);
	}
}
