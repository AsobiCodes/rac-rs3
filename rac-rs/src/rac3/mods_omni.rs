//! R&C3's side of the script-mod loader (build 32 OM; template `rac2/mods_omni.rs`): the three calls the game thread (`game.rs`) makes. The
//! loader itself is the engine's `omni` folder; this pack hands it `omni_bind::RAC3`. With no mod folder, `RAC_OMNI=0`, no mod switched on or no
//! `omniloader.dll` next to the exe nothing is loaded and `pad` / `tick` return at once. A script's error is the loader's: logged, the mod stopped.

use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicBool, Ordering};

/// After the machine is booted, before its first field.
pub fn init(c: &mut Cpu) {
	rac_engine::omni::host::set_dyn_value(crate::omni_pc::read);
	rac_engine::omni::host::set_dyn_command(crate::omni_mastery::command);
	rac_engine::omni::game_ext::set_cast(crate::omni_cast::cast);
	rac_engine::omni::game_ext::set_readers(crate::omni_bind::READERS);
	rac_engine::omni::game_ext::set_unbound(&crate::omni_bind::UNBOUND);
	rac_engine::omni::game_ext::set_call_rule(crate::omni_bind::call_rule); rac_engine::omni::game_ext::set_dyn_window(crate::omni_dyn::map);
	rac_engine::omni::game::set(&crate::omni_bind::RAC3);
	rac_engine::omni::init(&crate::omni_bind::RAC3, c);
	MODS_RUNNING.store(rac_engine::omni::live_settings::any_loaded(), Ordering::Relaxed);
}

static MODS_RUNNING: AtomicBool = AtomicBool::new(false);

/// 1 = the title and its pages, 2 = a map, 0 = neither was there yet.
static TITLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Is there no game to save: the title with its pages, or the start before it (a start from a quick save has a game at once)?
pub fn at_title() -> bool {
	match TITLE.load(Ordering::Relaxed) {
		0 => std::env::var_os("RAC3_STATE").is_none_or(|v| v.is_empty()),
		t => t == 1,
	}
}

/// A script mod is running (refreshed about once a second).
pub fn mods_running() -> bool {
	MODS_RUNNING.load(Ordering::Relaxed)
}

/// Before the field runs, after the pad is set: the mods' `on_pad` callbacks may change the report.
pub fn pad(c: &mut Cpu) {
	rac_engine::omni::pad(c);
}

/// After the field ran: events (level loaded / unloading), the mods' `on_frame`, their draw list.
pub fn tick(c: &mut Cpu) {
	let ram = &c.mem.ram;
	let level = crate::addrs::u32_at(ram, crate::addrs::CUR_LEVEL);
	let title = crate::modern2_title::is_up(ram);
	// Its other pages and a load say neither: the last word stays.
	let known = title || (matches!(level, Some(1..=39)) && crate::omni_bind::mode_of(ram, false) != crate::omni_bind::UNKNOWN_MODE);
	if known { TITLE.store(if title { 1 } else { 2 }, Ordering::Relaxed); }
	if mods_running() {
		crate::omni_art::inventory(ram);
		if known { rac_engine::omni::note_front(title); }
	}
	rac_engine::omni::tick(c);
	if rac_engine::omni::tick_no() % 50 == 1 {
		MODS_RUNNING.store(rac_engine::omni::live_settings::any_loaded(), Ordering::Relaxed);
	}
}

/// A Modern menu consumes buttons before the console reads the pad. Let
/// scripts filter the original report once, before that consumption. Keep
/// their pressure bytes intact when the native page didn't change anything.
pub fn menu_pad(m: &mut ee_oracle::Machine, field: u64, mut pb: u16, mut ps: [u8; 4], native: bool) {
	if rac_engine::ui::is_open() {
		crate::modern_open::field(&m.cpu.mem.ram, field, &mut pb, &mut ps, native);
		m.set_pad(pb, ps);
		pad(&mut m.cpu);
		m.set_pad(pb, ps);
		return;
	}
	m.set_pad(pb, ps);
	pad(&mut m.cpu);
	if let Some(r) = m.cpu.pad {
		pb = !u16::from_be_bytes([r[0],r[1]]);
		ps.copy_from_slice(&r[2..6]);
	}
	let before = (pb, ps);
	crate::modern_open::field(&m.cpu.mem.ram, field, &mut pb, &mut ps, native);
	if before != (pb, ps) { m.set_pad(pb, ps); }
}
