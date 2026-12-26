//! Gameplay tips look up their own row in the language table. They pass
//! that row's original pointer to both text measurement and drawing,
//! bypassing get-string. Give those two calls the same live key names.
//! Keep the language table, mission data and controller text intact.
use super::{keyboard, substitute, write_str, TEXT_MAX};
use crate::{menu_sites, nm3_hand as nh, pause_root::rd};
use ee_oracle::cpu::Cpu;
use ee_oracle::mem::Mem;
use std::sync::atomic::{AtomicU32, Ordering};

// PAL Island Strike, build 51, Hovership tutorial. get-string = 0x427250.
// The help box measures with the wrapper at 0x41f710, then draws directly
// at 0x4285b4. Both go through layout at 0x41de10, with the text in a2.
// Resolve the two calls per overlay and require agreement.
fn layout(ram: &[u8], root: u32) -> Option<u32> {
	let get = menu_sites::text_lookup(ram,root)?;
	let r = |a|rd(ram,a).unwrap_or_default();
	let measure = get+0x214;
	let draw = get+0x1364;
	if r(measure-12) != 0x0240_302d || r(measure)>>26 != 3 || r(measure+4) != 0x2407_ffff
		|| r(draw-32) != 0x0240_302d || r(draw)>>26 != 3 || r(draw+4) != 0x4600_6346 { return None; }
	let wrapper = nh::jal_of(&r,measure);
	let shared = nh::jal_of(&r,draw);
	if r(wrapper+4) != 0x0140_402d || r(wrapper+12) != r(draw)
		|| r(shared) != 0x27bd_fd10 || r(shared+0x30) != 0x00c0_b82d { return None; }
	Some(shared)
}

pub(crate) fn flushed(c: &mut Cpu, roots: &[u32]) {
	if !super::enabled() && !crate::pause_root::draw::configured() { return; }
	for &root in roots {
		if let Some(at) = layout(&c.mem.ram,root) {
			nh::install(c,at,"rc3_help_keys",hand);
		}
	}
}

// Other text goes through the same formatter, including menus and dialog.
// Accept the direct tip call or its measurement wrapper only.
pub(crate) fn from_tip(ram: &[u8], pc: u32, ret: u32) -> bool {
	if ret < 0x10_0028 || ret as usize >= ram.len() { return false; }
	let r = |a|rd(ram,a).unwrap_or_default();
	if r(ret-8)>>26 != 3 || nh::jal_of(&r,ret-8) != pc || r(ret-4) != 0x4600_6346 { return false; }
	(r(ret-40) == 0x0240_302d && r(ret-12) == 0x0008_4438)
		|| (r(ret-20) == 0x27bd_fff0 && r(ret-16) == 0x0140_402d)
}

/// The game's own string behind the transient buffer.
static SOURCE: AtomicU32 = AtomicU32::new(0);
pub(super) fn source() -> Option<u32> {
	Some(SOURCE.load(Ordering::Relaxed)).filter(|&a| a != 0)
}

fn spelled(mem: &mut Mem, ptr: u32) -> Option<u32> {
	// One transient buffer for the active tip. Neither call retains it.
	if ptr < 0x10_0000 { return None; }
	let bytes = mem.ram.get(ptr as usize..)?;
	let line = bytes.get(..bytes.iter().take(TEXT_MAX+1).position(|&b|b==0)?)?;
	// [b159 CONTROLS2] A tip about the Hovership or the turret names that one's keys, also before the player is in it.
	let id = crate::interact::text_id(&mem.ram,ptr).unwrap_or(0);
	let keys = super::substitute_as(line,None,super::Kind::of(id,false,super::kbm::play().sit))?;
	if keys.len() > TEXT_MAX { return None; }
	write_str(mem,super::TIP,&keys);
	SOURCE.store(ptr,Ordering::Relaxed);
	Some(super::TIP)
}

/// [b73 K, R3-TALK] Any other string that reaches the formatter still holding a controller glyph byte did not come through
/// the text lookup (a table pointer read directly, a widget's own string): the lookup's pool copies hold none. It is spelled
/// the way the lookup would spell it (the Menu layer's keys on a frozen menu screen). Stable pool copy for the first
/// `GENERIC_CAP` distinct strings (a caller may keep the pointer); after that the transient buffer, so a string that
/// changes every field (formatted numbers) cannot fill the pool the lookup uses.
const GENERIC_CAP: u32 = 64;
static GENERIC: AtomicU32 = AtomicU32::new(0);

/// A text the formatter can take: bytes of the PAL / US banks only (control bytes 0x10..0x19 are the glyphs).
fn texty(line: &[u8]) -> bool {
	!line.is_empty() && line.iter().all(|&b| matches!(b, 0x09 | 0x0a | 0x10..=0x19 | 0x20..=0x7e | 0x80..=0xff))
}

fn generic(mem: &mut Mem, ptr: u32) -> Option<u32> {
	if !(0x10_0000..0x200_0000).contains(&ptr) { return None; }
	let bytes = mem.ram.get(ptr as usize..)?;
	let line = bytes.get(..bytes.iter().take(TEXT_MAX+1).position(|&b|b==0)?)?.to_vec();
	if !texty(&line) || !super::gt::has_glyph(&line) && !super::words::any(&line) { return None; }
	let menu = crate::menu_keys::ctx(None,super::FROZEN.load(Ordering::Relaxed));
	let keys = substitute(&line,menu)?;
	if keys.len() >= TEXT_MAX { return None; }
	if GENERIC.load(Ordering::Relaxed) < GENERIC_CAP {
		let before = mem.rd32(super::DIR+4);
		if let Some(at) = super::place(mem,&line,menu,super::Kind::plain(),&keys,super::style(true)) {
			if mem.rd32(super::DIR+4) > before { GENERIC.fetch_add(1,Ordering::Relaxed); }
			if super::log_on() {
				eprintln!("rac3-play: prompts: direct text {:#x} -> {:#x} {:?}",ptr,at,String::from_utf8_lossy(&keys));
			}
			return Some(at);
		}
	}
	write_str(mem,super::TIP,&keys);
	SOURCE.store(ptr,Ordering::Relaxed);
	Some(super::TIP)
}

fn hand(c: &mut Cpu) -> bool {
	if crate::orbit_passage::consume(c) { return true; }
	if keyboard() {
		let original = c.g(6) as u32;
		let spelled = if from_tip(&c.mem.ram,c.pc,c.g(31) as u32) { spelled(&mut c.mem,original) } else { generic(&mut c.mem,original) };
		if let Some(ptr) = spelled {
			c.s(6,u64::from(ptr));
		}
	}
	// Continue the game's measurement or drawing at its original entry.
	false
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn help_keys_share_one_bounded_buffer_and_keep_the_controller_string() {
		rac_engine::input::kbm::ensure_table(&crate::kbm_table::TABLE);
		let mut mem = Mem::new();
		let a = 0x10_8000;
		let tip = b"Left\x18. Press \x10 or \x14 to ascend, \x13 or \x16 to descend. Right\x19 to aim, \x11 or \x15 to fire.";
		write_str(&mut mem,a,tip);
		assert_eq!(spelled(&mut mem,a),Some(super::super::TIP));
		let actual = |m:&Mem|m.ram[super::super::TIP as usize..].split(|&b|b==0).next().unwrap().to_vec();
		assert_eq!(actual(&mem),b"WASD. Press Space or V to ascend, E or RMB to descend. Mouse to aim, LMB or Ctrl to fire.");
		assert_eq!(&mem.ram[a as usize..a as usize+tip.len()],tip);
		assert_eq!(spelled(&mut mem,0x0a0000),None);
		assert_eq!(spelled(&mut mem,u32::MAX),None);
		write_str(&mut mem,a,b"Only text");
		assert_eq!(spelled(&mut mem,a),None);
		write_str(&mut mem,a,b"\x13 now");
		assert_eq!(spelled(&mut mem,a),Some(super::super::TIP));
		assert_eq!(actual(&mem),b"E now");
		write_str(&mut mem,a,&[0x10;TEXT_MAX]);
		assert_eq!(spelled(&mut mem,a),None);
	}

	#[test]
	fn relocated_help_callers_and_direct_hovership_text() {
		rac_engine::input::kbm::ensure_table(&crate::kbm_table::TABLE);
		if let Some(r) = crate::states::player_ram(50) {
			let get = menu_sites::text_lookup(&r,0x499330).unwrap();
			let at = layout(&r,0x499330).unwrap();
			assert!(from_tip(&r,at,get+0x136c));
			assert!(!from_tip(&r,at,get+0x1368));
			assert!(!from_tip(&r,at,u32::MAX));
		}
		let Some(path) = std::env::var_os("RAC3_CAPTURE_SHIP_TIP") else { return };
		let mut mem = Mem::new();
		mem.ram.copy_from_slice(&std::fs::read(path).unwrap());
		let at = layout(&mem.ram,0x48aa60).unwrap();
		assert_eq!(at,0x41de10);
		assert!(from_tip(&mem.ram,at,0x4285bc));
		assert!(from_tip(&mem.ram,at,0x41f724));
		assert!(!from_tip(&mem.ram,at,0x41f620));
		let holder = mem.rd32(0x1df840);
		let index = mem.rd32(0x2e6150);
		let text = mem.rd32(holder+index*16);
		assert_eq!(mem.rd32(holder+index*16+4),0x14d0);
		let buf = spelled(&mut mem,text).unwrap();
		let bytes = &mem.ram[buf as usize..];
		let label = bytes.split(|&b|b==0).next().unwrap();
		assert!(!super::super::gt::has_glyph(label));
		assert!(!label.windows(8).any(|s|s==b"the WASD"));
		assert!(label.windows(12).any(|s|s==b"Mouse to aim"));
		assert_eq!(mem.rd32(holder+index*16),text);
	}
}
