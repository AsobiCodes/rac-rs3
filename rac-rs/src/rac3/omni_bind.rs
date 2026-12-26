//! R&C3's part of the mod host (build 32 OM; the engine's `omni` folder is game-neutral, R&C2's part is `rac2/omni_bind.rs`): the binding built
//! into the exe, the RAM words the host reads and the readers. `RAC3` is handed to the host by `mods_omni::init`.
//!
//! Bound [C, each address's proof is in `omni_bind/rac3.json` and the notes it names]: bolts 0x142660, level word 0x1d545c, health 0x1a7430,
//! max health 0x142668, ammo 0x1427f0 + 4 * item, owned 0x142ca0 + item, the hero record (first record of the moby table, `omni_dyn.rs`), the
//! moby table. Level load / unload events come from the level word and the loader state (word 0x1d4b48 = 5 idle, exit flag 0x1d6674 = 1 while a
//! planet change loads, ls_timer.rs). The pack supplies a camera, collision, mode and pause readers, card events and PC fields.
//! `call_game` reaches only the functions of `FUNCS`, only between two fields while playing (`call_rule`).

use rac_engine::omni::clash::Feature;
use rac_engine::omni::game::{DiscNames, Game};
use rac_engine::omni::game_ext::Readers;

/// The binding text (mod interface 1.3): `omni/rac3.json` next to the exe overrides it.
pub const BINDING: &str = include_str!("omni_bind/rac3.json");

/// The loader state word (5 = idle), ls_timer.rs [C]. The exit flag (1 = a planet change is loading): addrs.rs `exit_flag`.
const LOADER_STATE: u32 = 0x1d4b48;

/// The one feature of ours a mod can replace: the keyboard table (`omni.take_input("keyboard")`), as R&C2.
pub static FEATURES: [Feature; 1] = [Feature { id: "rac-rs.kbm", label: "rac-rs keyboard table", hooks: &[], writes: &[], needs: &[] }];

/// The mode a script sees when no gameplay is known (a load, the title, a menu): not one of `modes`, so the host names it "unknown".
pub const UNKNOWN_MODE: u32 = 0xffff;

fn rd32(ram: &[u8], at: u32) -> Option<u32> {
	ram.get(at as usize..at as usize + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The cutscene mark [C, dumps `./om2`, b33 OM2]: the word 0x1a30b0 is 716 in play (levels 1, 2, 7, 29, 36, pause too) and 358 in
/// the videophone cutscene of level 20 (716 at field 40, 358 at 145 / 345 of state l20_2600) and the cutscene states of levels 12, 14, 16;
/// 0x1a30bc is 614 / 307 beside it [I: the cinematic view size].
const CUT_WORD: u32 = 0x1a30b0;
pub const MODE_PLAY: u32 = 0;
pub const MODE_PAUSE: u32 = 1;
pub const MODE_CUT: u32 = 2;
pub const MODE_VENDOR: u32 = 3;

/// A cutscene runs (pure, from RAM).
pub fn cutscene(ram: &[u8]) -> bool {
	rd32(ram, CUT_WORD).is_some_and(|v| v != 0 && v < 500)
}

/// The mode of RAM and the pause flag (pure; `mode` passes the live one): loader busy / exit flag / no hero = unknown (loading), a pause page
/// = pause, the cutscene mark = cutscene, else gameplay.
pub fn mode_of(ram: &[u8], paused: bool) -> u32 {
	let idle = rd32(ram, LOADER_STATE) == Some(5) && !exit(ram);
	if !idle || crate::omni_dyn::hero(ram).is_none() {
		UNKNOWN_MODE
	} else if paused {
		MODE_PAUSE
	} else if cutscene(ram) {
		MODE_CUT
	} else {
		MODE_PLAY
	}
}

pub fn mode(ram: &[u8]) -> Option<u32> {
	let mode = mode_of(ram, crate::pause_root::paused());
	if matches!(mode, MODE_PLAY | MODE_PAUSE) && rac_engine::ui::is_open() { return Some(UNKNOWN_MODE); }
	if matches!(mode, MODE_PLAY | MODE_PAUSE) && crate::omni_pc::vendor(ram).is_some() { return Some(MODE_VENDOR); }
	// The whole visit, his question, the armor and the way in and out too: a script must not change what he has just priced. Whether there is an
	// offer to put a page of its own over: `rac3.pc.shop_offers`.
	let shop = || rac_engine::devtune::f32("shop_mode", 0.) >= 0.5 && crate::vendor_native::current().is_some_and(|s| crate::vendor_native::open(ram, s));
	if mode == MODE_PLAY && shop() { return Some(MODE_VENDOR); }
	Some(mode)
}

/// A planet change is loading (the level word already names the new level).
pub fn exit(ram: &[u8]) -> bool {
	crate::addrs::exit_flag(ram) == Some(1) // [b159 P11c-1]
}

pub const READERS: Readers = Readers { mode, exit };

/// Every host entry is there; `call_game` knows only the functions of `FUNCS`.
pub static UNBOUND: [&str; 0] = [];

/// The game functions a script may call (`omni.fn`): number = address on map 22, each found by its whole code, once on each of the 34 maps.
/// `omni/rac3_funcs.txt` next to the exe wins over it.
pub const FUNCS: &str = include_str!("omni_bind/rac3_funcs.txt");

/// When a script may call them: between two fields while playing. Not from inside a hook: the searches of the game leave their finds in one
/// shared list (0x1ed8c0) and the scratchpad, which the function that is being hooked may still be reading.
pub fn call_rule(ram: &[u8], in_hook: bool) -> Option<&'static str> {
	if in_hook {
		Some("game functions can be called from on_frame only, not from inside a hook")
	} else if mode(ram) != Some(MODE_PLAY) {
		Some("game functions can be called only while playing (no load, pause, cutscene, vendor or menu)")
	} else {
		None
	}
}

fn no() -> bool {
	false
}

fn same(a: u32) -> u32 {
	a
}

fn pause_page(_ram: &[u8], _level_word: i32, mode: u32) -> Option<u32> {
	if mode!=MODE_PAUSE{return None}
	crate::pause_root::facts().map(|f| f.cur as u32)
}

type View = ([f32; 3], [f32; 3], [f32; 3], f32);

fn camera(ram: &[u8], level: u32) -> Option<View> {
	use crate::addrs::*;
	if rd32(ram,CUR_LEVEL)!=Some(level) || mode(ram)!=Some(MODE_PLAY){return None}
	thread_local! { static CACHE: std::cell::RefCell<Option<Addrs>> = const { std::cell::RefCell::new(None) }; }
	CACHE.with(|c|{
		let mut slot=c.borrow_mut();
		if !slot.as_ref().is_some_and(|a|a.valid(ram)){*slot=Addrs::find(ram)}
		let v=crate::addrs::View::read(ram,slot.as_ref()?)?;
		let f=v.basis.map(|r|r[2]);
		let cam=v.camera(v.aspect());
		Some((cam.pos,f,cam.up,cam.tan_half/rac_engine::viewer::PROJ_Y_RATIO))
	})
}

fn card(c: &ee_oracle::cpu::Cpu, tick: u64) -> Vec<rac_engine::omni::Event> {
	crate::omni_card::events(c,tick)
}

pub static RAC3: Game = Game {
	id: c"rac3",
	binding: BINDING,
	funcs: FUNCS,
	reloc: include_str!("omni_bind/rac3_reloc.txt"),
	data_map: "",
	levels: 40,
	level_word: crate::addrs::CUR_LEVEL,
	exit_word: 0, // [b159 P11c-1] unused: READERS' `exit` answers (the word moves on five levels)
	mode_word: 0,
	modes: &[(0, "gameplay"), (1, "pause"), (2, "cutscene"), (3, "vendor")],
	scene_modes: &[],
	menu_mode: MODE_PAUSE,
	pages: &[(0,"missions"),(1,"weapons"),(2,"gadgets"),(3,"quick_select"),(4,"items"),(5,"options"),(6,"help"),(7,"special")],
	exe_data_end: 0x1d_0000,
	vblank_wait: 0,
	hero_cell: 0,
	hero_state: 0,
	death_states: &[],
	hero_pos: 0,
	attach_matrices: 0,
	attach_list: &[],
	pad_words: [0, 0],
	new_game_level: 1,
	ng_plus: "",
	seg_collide: "",
	seg_record: 0,
	features: &FEATURES,
	hook_writes: &[],
	keyboard_feature: 0,
	icons: crate::omni_art::WEAPONS,
	icon_ids: (16,151),
	discs: DiscNames { pal: "pal", pal_native: "pal", usa: "pal" },
	usa: no,
	va: same,
	pause_page,
	camera,
	card,
};

#[cfg(test)]
mod tests {
	use super::*;

	fn ram(loader: u32, cut: u32) -> Vec<u8> {
		let mut r = vec![0u8; 0x40_0000];
		r[LOADER_STATE as usize..LOADER_STATE as usize + 4].copy_from_slice(&loader.to_le_bytes());
		r[CUT_WORD as usize..CUT_WORD as usize + 4].copy_from_slice(&cut.to_le_bytes());
		r
	}

	#[test]
	fn the_cutscene_mark_reads_358_as_a_cutscene_and_716_or_0_as_not() {
		assert!(cutscene(&ram(5, 358)) && !cutscene(&ram(5, 716)) && !cutscene(&ram(5, 0)));
	}

	#[test]
	fn a_busy_loader_is_unknown_whatever_the_flags() {
		assert_eq!(mode_of(&ram(4, 358), true), UNKNOWN_MODE);
		assert_eq!(mode_of(&ram(5, 716), false), UNKNOWN_MODE, "no hero record in an empty RAM");
		assert!(!RAC3.modes.iter().any(|m| m.0 == UNKNOWN_MODE));
	}
}
