//! [PC] [b22 K] Button prompts that name the keyboard keys (R3-21; R&C2 `rac2/pc_prompts.rs`, R&C1 `rac1/retail/prompts.rs`; the
//! naming is the engine's `engine/input/glyph_text.rs`).
//!
//! It calls the index finder (jal, Veldin 0x41a808, a leaf:
//! no stack) and answers [HOLDER] + 16 * index (HOLDER = lui / lw, Veldin 0x1dfcc0), or gp + LIT (the "Paradox ERR" literal) for a
//! missing id. The copies of the other levels differ only in the jal target (+0x8), the literal's gp offset (+0x14) and the holder's
//! lui / lw halves (+0x20, +0x24): `SPEC` masks them and matches exactly once per level (level 35: twice, a second copy at
//! 0x1644398, as the pause root's handler). Recompiled span 0x41a878..0x41a8b4 = the spec's length [C, gen1 r3l1_24 `Fn` table].
//! Unlike R&C2's, R&C3's stick glyphs come after a word: "Left\x18" is the left stick, "Right\x19" the right one ("ZOOM\x19").
//!
//! THE HAND: with a controller (or `keyprompts=off`) it declines and retail's lookup runs untouched. With the keyboard it runs the same
//! instructions (the stack word, the finder call, the result registers) and, for a string that holds a glyph, answers a pool copy.
//!
//! In game RAM, so a quick save keeps the pointers retail cached with
//! the texts they point at (R&C2's design; entries are never reused, a device or binding change rewrites them in place).
//!
//! Device (R&C2's rule): the controller (retail glyphs) until the first key, mouse button, wheel or clear mouse movement; real pad
//! input makes it the controller again; the game thread takes the verdict once per field (`begin_field`). In a menu (the Menu
//! layer's context, `menu_keys::ctx`) a short line that starts with a glyph (a legend: "\x10 SELECT", "\x12 BACK") names the MENU
//! keys: confirm Enter, back Esc, L1 / R1 Q / E; sentences keep the play keys.
//! Dev: `RAC3_PROMPT_DEV=from-to:kb|pad;...` forces the device per field; `RAC3_PROMPT_LOG=1` logs each answered string.
use ee_oracle::cpu::Cpu;
use ee_oracle::hs_reloc::{Reloc, RelocHand};
use ee_oracle::mem::Mem;
use rac_engine::input::glyph_text::{self as gt, Device, MoveSum};
use rac_engine::input::kbm::{self, MenuCtx};
use crate::prompt_kind::Kind;
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// The Veldin text lookup (0x41a878, 0x3c bytes) with the per-level fields masked
const SPEC: &str = "reloc text_lookup entry 0x41a878 len 0x3c\nmhash 0x45693d8037745b4c\nmask 0x8 0x3ffffff\nmask 0x14 0xffff\nmask 0x20 0xffff\nmask 0x24 0xffff\n";
/// Instructions of the lookup itself on the found path (the finder counts its own).
const EST: u64 = 12;

/// R&C3's stick glyphs (module doc): 0x18 after "Left", 0x19 after "Right".
const LSTICK3: u8 = 0x18;
const RSTICK3: u8 = 0x19;

pub const POOL: u32 = 0xA0000;
const POOL_END: u32 = 0xA8000;
/// Directory: magic, count, next free pool byte, style; then `REC`-byte records (at, cap, orig_at, orig_len, menu lo, menu hi).
const DIR: u32 = 0xA8000;
// Even the smallest stored entry uses 64 pool bytes, so <=512 slots
// can be live. Reserve the unused last KiB for non-retained help text.
const TIP: u32 = 0xB0000 - (TEXT_MAX as u32 + 1);
pub(crate) mod tips;
mod words;
const MAGIC: u32 = 0x3350_4350; // "PCP3"
const REC: u32 = 32;
const MAX_RECS: u32 = (TIP - DIR - 0x10) / REC;
/// Room an entry keeps for longer key names after a rebind.
const SPARE: usize = 32;
/// Longest spelled text answered.
const TEXT_MAX: usize = 0x3ff;
/// A legend line in a menu: starts with a glyph and is at most this long.
const LEGEND_MAX: usize = 40;

/// Retail glyphs until the first key / mouse input (runs without any input stay byte-identical to retail).
static DEVICE: Device = Device::starting(false);
static SWAP: AtomicBool = AtomicBool::new(false);
static FIELD: AtomicU32 = AtomicU32::new(0);
/// The Menu layer's state of this field (game thread, `begin_field`).
static FROZEN: AtomicBool = AtomicBool::new(false);

/// True when the player's last real input was the keyboard or mouse.
pub fn keyboard_in_use() -> bool {
	DEVICE.keyboard_now()
}

fn reloc() -> &'static Reloc {
	static R: OnceLock<Reloc> = OnceLock::new();
	R.get_or_init(|| Reloc::parse(SPEC).expect("the text lookup spec parses"))
}

/// `keyprompts` (pc_options, default on): key names in the prompts while the keyboard is in use.
pub fn enabled() -> bool {
	static ON: OnceLock<bool> = OnceLock::new();
	*ON.get_or_init(|| !crate::options::extra("keyprompts").is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "off" | "0" | "false")))
}

/// Registers the hand (game.rs `boot`, before the recompiled table is built).
pub fn register() {
	static HAND: RelocHand = RelocHand { name: "text_lookup", reloc, est: EST, f: lookup };
	if enabled() {
		ee_oracle::rec::register_reloc_hand(&HAND);
	}
}

// ---- device (window thread notes, game thread takes) ---------------------------------------------------------------

fn moved(dist: f32) {
	static M: Mutex<Option<(Instant, MoveSum)>> = Mutex::new(None);
	let Ok(mut g) = M.lock() else { return };
	let (t0, sum) = g.get_or_insert_with(|| (Instant::now(), MoveSum::default()));
	if sum.add(t0.elapsed().as_millis() as u64 + 1000, dist) {
		DEVICE.note_keyboard();
	}
}

/// Raw mouse motion (host.rs `device_event`).
pub fn note_motion(dx: f64, dy: f64) {
	moved((dx * dx + dy * dy).sqrt() as f32);
}

/// Window events (host.rs `window_event`, before anything eats them): key / mouse button presses and the wheel are the keyboard.
pub fn note_window_event(e: &winit::event::WindowEvent) {
	use winit::event::{ElementState, WindowEvent};
	match e {
		WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => DEVICE.note_keyboard(),
		WindowEvent::MouseInput { state: ElementState::Pressed, .. } | WindowEvent::MouseWheel { .. } => DEVICE.note_keyboard(),
		_ => {}
	}
}

/// The controller's state of this poll (input.rs `poll_std`): real input makes it the device.
pub fn note_pad(now: &rac_engine::input::pad::PadState) {
	static PREV: Mutex<Option<rac_engine::input::pad::PadState>> = Mutex::new(None);
	let Ok(mut p) = PREV.lock() else { return };
	if p.as_ref().is_some_and(|prev| rac_engine::input::pad::pad_activity(prev, now)) {
		DEVICE.note_pad();
	}
	*p = Some(*now);
}

fn dev_script(field: u32) -> Option<bool> {
	static S: OnceLock<String> = OnceLock::new();
	let s = S.get_or_init(|| std::env::var("RAC3_PROMPT_DEV").unwrap_or_default());
	if s.is_empty() { None } else { gt::scripted(s, field) }
}

/// Game thread, before each field: the device of this field's texts (`frozen`: the window's frozen-screen flag).
pub fn begin_field(mem: &mut Mem, field: u64, frozen: bool, swap: bool) {
	SWAP.store(swap, Ordering::Relaxed);
	crate::kbm_canary::before(mem, field);
	begin_field_inner(mem, field, frozen);
	crate::kbm_canary::after(mem);
}

fn begin_field_inner(mem: &mut Mem, field: u64, frozen: bool) {
	let field = field as u32;
	let changed = DEVICE.begin_field(dev_script(field));
	FROZEN.store(frozen, Ordering::Relaxed);
	if !enabled() {
		return;
	}
	FIELD.store(field, Ordering::Relaxed);
	if let Some(kb) = changed {
		eprintln!("rac3-play: prompts: {} prompts from field {field}", if kb { "keyboard" } else { "gamepad" });
	}
	sync(mem, style(DEVICE.keyboard_now()));
}

// ---- names ---------------------------------------------------------------------------------------------------------

/// The Menu-layer key of glyph `code` on a menu screen: confirm Enter, back Esc, other bits the first key of the Menu layer that
/// presses them (L1 / R1: Q / E); None = the play key stands.
fn menu_name(code: u8, m: &MenuCtx) -> Option<Cow<'static, [u8]>> {
	let bit = crate::button_swap::swap(gt::glyph_bit(code)?, SWAP.load(Ordering::Relaxed));
	if bit == m.confirm {
		return Some(Cow::Borrowed(b"Enter"));
	}
	if bit == m.back {
		return Some(Cow::Borrowed(b"Esc"));
	}
	Some(Cow::Owned(kbm::prompt::menu_key_name(bit)?.into_bytes()))
}

/// A menu legend glyph no Menu-layer key presses: the game-layer name, but never the mouse button (in the Menu layer the left
/// button is `Alt`, so a prompt naming "LMB" for Circle would name a button that does nothing there) unless it is the Alt bit.
fn menu_fallback(code: u8, m: &MenuCtx) -> Option<Cow<'static, [u8]>> {
	let bit = crate::button_swap::swap(gt::glyph_bit(code)?, SWAP.load(Ordering::Relaxed));
	if bit == m.alt {
		return Some(Cow::Borrowed(b"LMB"));
	}
	let binds = kbm::binds();
	let name = crate::kbm_table::TABLE.actions.iter().enumerate()
		.filter(|(_, a)| a.output == kbm::Output::Pad(bit))
		.flat_map(|(i, _)| binds.0[i].iter().flatten().copied())
		.find(|i| !matches!(i, kbm::Input::Mouse(_) | kbm::Input::Wheel(_)))?;
	Some(Cow::Owned(kbm::names::short_name(name).into_bytes()))
}

/// [b159 CONTROLS2] The key that does what pad button `bit` means in situation `sit`; `interaction` = the button of an offered
/// prompt (prompt_kind.rs). One naming for a textured cue and a byte in a sentence.
fn name_in(bit: u16, sit: kbm::Sit, interaction: bool) -> String {
	let bit = crate::button_swap::swap(bit, SWAP.load(Ordering::Relaxed));
	// In a vehicle the key of the row that does it, not the one Cross or Square has on foot. Classic PC keeps its one meaning per key.
	let bit = if interaction || kbm::layout() == kbm::Layout::Classic { bit } else { ride_twin(bit, sit) };
	let strafe = || match bit { 1 => kbm::key_name(2, sit, false), 2 => kbm::key_name(1, sit, false), _ => None };
	kbm::key_name(bit, sit, interaction).or_else(strafe).unwrap_or_else(|| gt::NONE.into())
}

/// The PS2 button that has the row in a vehicle, of two that do the same there [C, our notes section 3]: "Cross or L1 to ascend" in the
/// Hovership, "Circle or R1 to fire" in all of them. [b159 CONTROLS2]
fn ride_twin(bit: u16, sit: kbm::Sit) -> u16 {
	match (sit, bit) {
		(kbm::Sit::Fly, 0x40) => 4,
		(kbm::Sit::Fly, 0x80) => 1,
		(kbm::Sit::Fly | kbm::Sit::Drive | kbm::Sit::Turret, 8) => 0x20,
		_ => bit,
	}
}

/// What may stand between two buttons of which either will do, in the disc's five languages.
const EITHER: [&[u8]; 6] = [b" or ", b" ou ", b" oder ", b" o ", b"/", b" / "];

/// The key for pad button `bit` now. [b159 CONTROLS2] On a menu screen Square is the Menu layer's key: the wrench key changes tabs there.
pub(crate) fn live_name(bit: u16) -> String {
	if bit == 0x80 && let Some(m) = crate::menu_keys::ctx(None, FROZEN.load(Ordering::Relaxed)) && let Some(v) = menu_name(0x13, &m) {
		return String::from_utf8_lossy(&v).into_owned();
	}
	name_in(bit, kbm::play().sit, false)
}

// Read the original bytes only for a complete retained prompt record.
pub(crate) fn prompt_original(ram: &[u8], ptr: u32) -> Option<&[u8]> {
	use crate::pause_root::rd;
	if !(POOL..POOL_END).contains(&ptr) || rd(ram, DIR)? != MAGIC { return None; }
	let n = rd(ram, DIR + 4)?;
	if n > MAX_RECS { return None; }
	for i in 0..n {
		let row = DIR + 16 + REC * i;
		if rd(ram, row)? != ptr { continue; }
		let src = rd(ram, row + 8)?;
		let end = src.checked_add(rd(ram, row + 12)?)?;
		if ptr.checked_add(rd(ram, row + 4)?)? != src || src <= ptr || end >= POOL_END
			|| *ram.get(end as usize)? != 0 { return None; }
		return ram.get(src as usize..end as usize);
	}
	None
}

pub(crate) fn vendor_copy(bytes: &[u8]) -> Cow<'_, [u8]> {
	if !keyboard() { return Cow::Borrowed(bytes); }
	Cow::Owned(spell(bytes, |_, code| {
		let m = crate::menu_keys::RETAIL;
		menu_name(code, &m).or_else(|| menu_fallback(code, &m)).or_else(|| play_name(code, kbm::play().sit, false))
	}))
}

pub(crate) fn response_key(bit: u16) -> String {
	let code = match bit { 0x40 => 0x10, 0x20 => 0x11, 0x80 => 0x13, _ => 0x12 };
	let menu = crate::menu_keys::ctx(None, FROZEN.load(Ordering::Relaxed));
	let name = menu.as_ref().and_then(|m| menu_name(code, m).or_else(|| menu_fallback(code, m)));
	name.map_or_else(|| live_name(bit), |v| String::from_utf8_lossy(&v).into_owned())
}

pub(crate) fn physical_symbol(s: rac_engine::ui::prim::Symbol) -> rac_engine::ui::prim::Symbol {
	use rac_engine::ui::prim::Symbol;
	match (SWAP.load(Ordering::Relaxed), s) {
		(true, Symbol::Cross) => Symbol::Circle,
		(true, Symbol::Circle) => Symbol::Cross,
		_ => s,
	}
}

/// [P90 UI] The lead of a menu button: the key's name, or the pad symbol the player presses (after the button swap).
pub(crate) fn lead(look: crate::modern2_pause::Look, s: rac_engine::ui::prim::Symbol, key: &str) -> String {
	rac_engine::ui::inline::lead(look.device, look.glyphs, physical_symbol(s), key)
}

/// START / SELECT written as words get the key of the device in use.
pub(crate) fn button_words(s: &[u8]) -> Cow<'_, [u8]> {
	if keyboard() { words::spell(s, live_name) } else { Cow::Borrowed(s) }
}

pub(crate) fn keyboard() -> bool { keyboard_in_use() && enabled() }

/// Native descriptions are read directly from the bank, bypassing the game's text lookup.
/// A control inside help describes play, even when the reader has paused the game.
pub(crate) fn description(bytes: &[u8], keyboard: bool) -> Cow<'_, [u8]> {
	let bytes = bytes.split(|&v| v == 0).next().unwrap_or_default();
	if keyboard && let Some(s) = substitute(bytes,None) { return Cow::Owned(s); }
	Cow::Borrowed(bytes)
}

/// R&C3's play name of a glyph: the sticks by R&C3's codes (the mouse turns the camera), the buttons by the engine's naming.
fn play_name(code: u8, sit: kbm::Sit, interaction: bool) -> Option<Cow<'static, [u8]>> {
	match code {
		LSTICK3 => Some(Cow::Owned(kbm::stick_name_in(true, sit).into_bytes())),
		RSTICK3 => Some(Cow::Borrowed(&b"Mouse"[..])),
		c => Some(Cow::Owned(name_in(gt::glyph_bit(c)?, sit, interaction).into_bytes())),
	}
}

/// "Left\x18" -> "\x18", "Right\x19" -> "\x19": the stick's name replaces the word and its picture.
fn drop_stick_words(s: &[u8]) -> Cow<'_, [u8]> {
	if !s.iter().any(|&b| b == LSTICK3 || b == RSTICK3) {
		return Cow::Borrowed(s);
	}
	let mut o: Vec<u8> = Vec::with_capacity(s.len());
	let mut iter = s.iter().copied();
	while let Some(b) = iter.next() {
		if b == 0x80 {
			o.push(b);
			o.extend(iter.next());
			continue;
		}
		let word: &[u8] = match b {
			LSTICK3 => b"Left",
			RSTICK3 => b"Right",
			_ => b"",
		};
		if !word.is_empty() && o.len() >= word.len() && o[o.len() - word.len()..].eq_ignore_ascii_case(word) {
			o.truncate(o.len() - word.len());
			// "use the Left stick" becomes "use WASD". Keep the
			// article before "Mouse" when naming the right stick.
			if b == LSTICK3 && o.ends_with(b" the ") {
				o.truncate(o.len() - 4);
			}
		}
		o.push(b);
	}
	Cow::Owned(o)
}

/// `s` with its glyphs spelled out (`menu`: the Menu layer's context of the screen on show).
pub fn substitute(s: &[u8], menu: Option<MenuCtx>) -> Option<Vec<u8>> {
	substitute_as(s, menu, Kind::plain())
}

/// `substitute` for a text whose meaning is known (prompt_kind.rs). [b159 CONTROLS2]
fn substitute_as(s: &[u8], menu: Option<MenuCtx>, kind: Kind) -> Option<Vec<u8>> {
	substitute_with(s, menu, kind, |name| name)
}

/// A key's name between these two bytes (no string of the disc holds them): `whole` marks them for the PC's own text.
pub(crate) const NAME: [u8; 2] = [2, 3];

fn marked(name: Vec<u8>) -> Vec<u8> {
	[&NAME[..1], &name, &NAME[1..]].concat()
}

/// The whole string around `addr`: a hint or a radio message is handed over line by line, cut where the lines of the text it had when
/// it opened ended (keys may have other names since, or the save comes from the other device). Returns where it begins, how far into
/// it `addr` lies and the text with the live key names marked.
pub(crate) fn whole(ram: &[u8], addr: u32) -> Option<(u32, u32, Vec<u8>)> {
	use crate::pause_root::rd;
	let text = |at: u32| {
		let s = ram.get(at as usize..)?;
		s.get(..s.iter().take(TEXT_MAX + 1).position(|&b| b == 0)?)
	};
	let (mut from, mut source, mut menu, mut kind) = (None, None, None, Kind::plain());
	if (POOL..POOL_END).contains(&addr) && rd(ram, DIR)? == MAGIC {
		for i in 0..rd(ram, DIR + 4)?.min(MAX_RECS) {
			let row = DIR + 16 + REC * i;
			let at = rd(ram, row)?;
			if addr < at || addr >= at.saturating_add(rd(ram, row + 4)?) { continue; }
			let word = rd(ram, row + 16)? as u64 | (rd(ram, row + 20)? as u64) << 32;
			(from, source, menu, kind) = (Some(at), text(rd(ram, row + 8)?), word_menu(word), Kind::from_bits(word));
		}
	} else if addr >= TIP && addr <= TIP + TEXT_MAX as u32 && let Some(at) = tips::source() {
		let id = crate::interact::text_id(ram, at).unwrap_or(0);
		(from, source, kind) = (Some(TIP), text(at), Kind::of(id, false, kbm::play().sit));
	}
	let from = match from {
		Some(v) => v,
		None => {
			let low = addr.saturating_sub(TEXT_MAX as u32);
			low + ram.get(low as usize..addr as usize)?.iter().rposition(|&b| b == 0).map(|i| i as u32 + 1)?
		}
	};
	let source = source.or_else(|| text(from))?;
	let named = keyboard().then(|| substitute_with(source, menu, kind, marked)).flatten();
	Some((from, addr - from, named.unwrap_or_else(|| source.to_vec())))
}

fn substitute_with(s: &[u8], menu: Option<MenuCtx>, kind: Kind, wrap: fn(Vec<u8>) -> Vec<u8>) -> Option<Vec<u8>> {
	if !gt::has_glyph(s) && !words::any(s) {
		return None;
	}
	let legend = !s.is_empty() && (gt::CROSS..=gt::R2).contains(&s[0]) && s.len() <= LEGEND_MAX;
	let named = words::spell(s, |bit| String::from_utf8_lossy(&wrap(name_in(bit, kind.at, false).into_bytes())).into_owned());
	let t = drop_stick_words(&named);
	let m = menu.filter(|_| legend);
	let value = spell(&t, |i, b| m.as_ref().and_then(|m| menu_name(b, m).or_else(|| menu_fallback(b, m))).or_else(|| play_name(b, kind.at, kind.interact(i))).map(|n| Cow::Owned(wrap(n.into_owned()))));
	(value != s).then_some(value)
}

/// `gt::spell` with a space between a name and a letter or digit it would touch ("ZOOM" -> "ZOOM Mouse", "PREV" -> "E PREV").
fn spell(t: &[u8], name: impl Fn(usize, u8) -> Option<Cow<'static, [u8]>>) -> Vec<u8> {
	let mut o = Vec::with_capacity(t.len() + 16);
	let mut it = t.iter().copied().enumerate();
	let mut last: Option<(Vec<u8>, usize)> = None; // the name before and where it ends in `o`
	while let Some((i,b)) = it.next() {
		// In the PAL bank the next byte belongs to the accented letter, including 0x10..0x19.
		if b == 0x80 {
			o.push(b);
			o.extend(it.next().map(|(_,c)| c));
			continue;
		}
		match name(i, b) {
			Some(k) => {
				// "Space or Space" is "Space": both PS2 buttons are the same key. [b159 CONTROLS2]
				if let Some((name, end)) = &last && name[..] == k[..] && EITHER.contains(&&o[*end..]) {
					o.truncate(*end);
					continue;
				}
				if o.last().is_some_and(|c: &u8| c.is_ascii_alphanumeric()) {
					o.push(b' ');
				}
				o.extend_from_slice(&k);
				last = Some((k.to_vec(), o.len()));
				if t.get(i + 1).is_some_and(|c| c.is_ascii_alphanumeric()) {
					o.push(b' ');
				}
			}
			None => o.push(b),
		}
	}
	o
}

// ---- the pool (R&C2's design, `rac2/pc_prompts.rs`) ------------------------------------------------------------------

/// Style word: 0 pad (glyph text), 1 keyboard; the bindings' hash in bits 8..32 (a rebind restyles the cached entries).
fn style(keyboard: bool) -> u32 {
	if keyboard { 1 | ((SWAP.load(Ordering::Relaxed) as u32) << 1) | binds_gen() << 8 } else { 0 }
}

/// A 24-bit hash of the live key and mouse bindings, the layout, the situation and the offer (`kbm::change_gen`).
pub fn binds_gen() -> u32 {
	use std::hash::{Hash, Hasher};
	let mut h = std::collections::hash_map::DefaultHasher::new();
	kbm::binds().0.hash(&mut h);
	kbm::change_gen().hash(&mut h); // [b159 CONTROLS2]
	(h.finish() as u32) & 0x00ff_ffff
}

fn menu_word(m: Option<MenuCtx>) -> u64 {
	m.map_or(0, |m| 1 << 63 | (m.sticks as u64) << 48 | (m.alt as u64) << 32 | (m.back as u64) << 16 | m.confirm as u64)
}

fn word_menu(w: u64) -> Option<MenuCtx> {
	(w >> 63 == 1).then(|| MenuCtx { confirm: w as u16, back: (w >> 16) as u16, alt: (w >> 32) as u16, sticks: (w >> 48) & 1 == 1 })
}

struct Rec {
	at: u32,
	cap: usize,
	orig: Vec<u8>,
	menu: Option<MenuCtx>,
	kind: Kind, // [b159 CONTROLS2] shares the menu word
}

fn read_bytes(mem: &mut Mem, at: u32, n: usize) -> Vec<u8> {
	(0..n as u32).map(|i| mem.rd8(at + i)).collect()
}

/// The records in RAM; None when the directory is missing or not sane (then nothing is answered or rewritten).
fn records(mem: &mut Mem) -> Option<Vec<Rec>> {
	if mem.rd32(DIR) != MAGIC {
		return None;
	}
	let n = mem.rd32(DIR + 4);
	if n > MAX_RECS {
		return None;
	}
	let mut v = Vec::with_capacity(n as usize);
	for i in 0..n {
		let r = DIR + 0x10 + REC * i;
		let (at, cap, oat, olen) = (mem.rd32(r), mem.rd32(r + 4), mem.rd32(r + 8), mem.rd32(r + 12));
		let word = mem.rd32(r + 16) as u64 | (mem.rd32(r + 20) as u64) << 32;
		let (menu, kind) = (word_menu(word), Kind::from_bits(word));
		let ok = |a: u32, l: u32| a >= POOL && a.checked_add(l).is_some_and(|e| e <= POOL_END);
		if !ok(at, cap) || !olen.checked_add(1).is_some_and(|len| ok(oat, len)) || cap == 0 {
			return None;
		}
		v.push(Rec { at, cap: cap as usize, orig: read_bytes(mem, oat, olen as usize), menu, kind });
	}
	Some(v)
}

/// Per field: the entries hold the texts of `want` (restyled in place when a state load or a device change left another style).
fn sync(mem: &mut Mem, want: u32) {
	if mem.rd32(DIR) == MAGIC && mem.rd32(DIR + 12) != want {
		restyle(mem, want);
	}
}

/// The pool address for `orig` with this meaning on this kind of screen with `spelled` written there; None when it does not fit.
fn place(mem: &mut Mem, orig: &[u8], menu: Option<MenuCtx>, kind: Kind, spelled: &[u8], st: u32) -> Option<u32> {
	if mem.rd32(DIR) != MAGIC {
		mem.wr32(DIR + 4, 0);
		mem.wr32(DIR + 8, POOL);
		mem.wr32(DIR + 12, st);
		mem.wr32(DIR, MAGIC);
	}
	let recs = records(mem)?;
	let mw = menu_word(menu) | kind.bits();
	if let Some(r) = recs.iter().find(|r| r.orig == orig && menu_word(r.menu) | r.kind.bits() == mw) {
		if spelled.len() >= r.cap {
			return None;
		}
		write_str(mem, r.at, spelled);
		return Some(r.at);
	}
	let (n, next) = (recs.len() as u32, mem.rd32(DIR + 8));
	let cap = (spelled.len().max(orig.len()) + 1 + SPARE + 15) & !15;
	let ocap = (orig.len() + 1 + 15) & !15;
	if n >= MAX_RECS || !(POOL..=POOL_END).contains(&next) || next as usize + cap + ocap > POOL_END as usize {
		return None;
	}
	let (at, oat) = (next, next + cap as u32);
	write_str(mem, oat, orig);
	write_str(mem, at, spelled);
	let r = DIR + 0x10 + REC * n;
	for (k, w) in [at, cap as u32, oat, orig.len() as u32, mw as u32, (mw >> 32) as u32].into_iter().enumerate() {
		mem.wr32(r + 4 * k as u32, w);
	}
	mem.wr32(DIR + 8, oat + ocap as u32);
	mem.wr32(DIR + 4, n + 1);
	Some(at)
}

/// Every entry gets the text of style `st` in place (retail may hold its pointer).
fn restyle(mem: &mut Mem, st: u32) {
	let Some(recs) = records(mem) else { return };
	for e in &recs {
		let kb = (st & 1 != 0).then(|| substitute_as(&e.orig, e.menu, e.kind)).flatten().filter(|n| n.len() < e.cap);
		write_str(mem, e.at, kb.as_deref().unwrap_or(&e.orig));
	}
	mem.wr32(DIR + 12, st);
}

/// Writes `s` + NUL at `at` when its bytes differ.
fn write_str(mem: &mut Mem, at: u32, s: &[u8]) {
	if !(0..=s.len()).all(|i| mem.rd8(at + i as u32) == s.get(i).copied().unwrap_or(0)) {
		for (i, b) in s.iter().chain(&[0]).enumerate() {
			mem.wr8(at + i as u32, *b);
		}
	}
}

// ---- the hand ------------------------------------------------------------------------------------------------------

fn sx(v: u32) -> u64 {
	v as i32 as i64 as u64
}

/// The lookup hand (c.pc = the copy's entry).
pub fn lookup(c: &mut Cpu) -> bool {
	if !DEVICE.keyboard_now() {
		return false;
	}
	let pc = c.pc;
	let (wj, wl, wh, wo) = (c.mem.rd32(pc + 0x8), c.mem.rd32(pc + 0x14), c.mem.rd32(pc + 0x20), c.mem.rd32(pc + 0x24));
	let find = ((wj & 0x03ff_ffff) << 2) | (pc.wrapping_add(0xc) & 0xf000_0000);
	let lit = wl as u16 as i16 as i32 as u32;
	let holder = (wh << 16).wrapping_add(wo as u16 as i16 as i32 as u32);
	let (ra, sp0) = (c.g(31), c.g(29));
	let id = c.g(4) as u32;
	let sp = (sp0 as u32).wrapping_sub(0x10);
	c.s(29, sx(sp));
	c.mem.wr64(sp, ra);
	// The finder is a leaf (Veldin 0x41a808: no stack, ra only returns), so `call`'s own return address changes nothing it writes.
	c.call(find);
	let idx = c.g(2);
	let gp = c.g(28) as u32;
	c.s(2, sx(gp.wrapping_add(lit)));
	c.s(3, sx((idx as u32) << 4));
	let mut ptr = 0;
	if (idx as i64) >= 0 {
		let base = c.mem.rd32(holder);
		let v1 = ((idx as u32) << 4).wrapping_add(base);
		c.s(3, sx(v1));
		ptr = c.mem.rd32(v1);
		c.s(2, sx(ptr));
	}
	c.s(31, ra);
	c.s(29, sp0);
	if (0x100000..0x200_0000).contains(&ptr) {
		answer(c, ptr, Kind::of(id, crate::interact::from_claim(ra as u32), kbm::play().sit)); // [b159 CONTROLS2]
	}
	true
}

/// A found string: the pool copy with its glyphs spelled out, when it holds one.
fn answer(c: &mut Cpu, ptr: u32, kind: Kind) {
	let mut s = Vec::with_capacity(128);
	while s.len() < 0x300 {
		let b = c.mem.rd8(ptr + s.len() as u32);
		if b == 0 {
			break;
		}
		s.push(b);
	}
	let menu = crate::menu_keys::ctx(None, FROZEN.load(Ordering::Relaxed));
	let Some(n) = substitute_as(&s, menu, kind).filter(|n| n.len() < TEXT_MAX) else { return };
	let Some(at) = place(&mut c.mem, &s, menu, kind, &n, style(true)) else { return };
	if log_on() {
		eprintln!("rac3-play: prompts: field {} {:#x} -> {:#x} {:?}", FIELD.load(Ordering::Relaxed), ptr, at, String::from_utf8_lossy(&n));
	}
	c.s(2, sx(at));
}

fn log_on() -> bool {
	static ON: OnceLock<bool> = OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_PROMPT_LOG").is_ok_and(|v| v == "1"))
}

#[cfg(test)]
#[path = "kbm_prompts_tests.rs"]
mod tests;
