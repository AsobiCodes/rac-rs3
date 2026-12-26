//! [PC] [b22 RU] Controller rumble (Controls > Controller > Vibration, key `rumble` = on | off). R&C3's libpad call scePadSetActDirect
//! (EE 0x12f918; args port, slot, 6 actuator bytes) copies the bytes to IOP RAM that nothing reads. A host stub at its entry (the retail
//! code still runs after it) takes the bytes of port 0 slot 0: byte 0 = small motor (0 / 1), byte 1 = big motor (0..=255) (libpad's
//! default actuator alignment). `tick` (once per field, game.rs) hands them to the engine's `input::rumble` (XInput), or zeros while the
//! row is Off. Trace of the only setter: stub `act_direct` -> MOTORS -> `tick` -> `rac_engine::input::rumble::set`.
//! Logs (RAC3_LOG): every SetActDirect call with its bytes; (RAC_RUMBLE_LOG, engine): every XInputSetState with its return code.
use crate::pc_controls::row;
use ee_oracle::cpu::Cpu;
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, RowKind, UiRow, T5};
use std::sync::atomic::{AtomicU64, Ordering};

pub const KEY: &str = "rumble";
/// Row default: 0 = Off.
pub const DEFAULT_IDX: i32 = 0;
/// scePadSetActDirect and its first four code words.
const ACT: u32 = 0x12f918;
/// The game's vibration flag of port 0 (0 in every saved state: nothing sets it in the PAL menus).
const VIB_FLAG: u32 = 0x14_39fe;
const SIG: [u32; 4] = [0x27bd_ff40, 0xffb2_00a0, 0xffb1_0090, 0x00a0_902d];
/// The last six actuator bytes the game sent (port 0, slot 0), little endian in a u64.
static MOTORS: AtomicU64 = AtomicU64::new(0);
/// SetActDirect calls of port 0 slot 0 so far (log only).
static CALLS: AtomicU64 = AtomicU64::new(0);

pub const ROW: UiRow = row(
	KEY,
	RowKind::Choice,
	["Vibration", "Vibration", "Vibration", "Vibraci\u{f3}n", "Vibrazione"],
	[
		"Controller rumble (Xbox-style pads). The game's own rumble: hits, recoil, explosions.",
		"Vibration de la manette (manettes de type Xbox) : coups, recul, explosions.",
		"Controller-Vibration (Xbox-artige Pads): Treffer, R\u{fc}cksto\u{df}, Explosionen.",
		"Vibraci\u{f3}n del mando (mandos tipo Xbox): golpes, retroceso, explosiones.",
		"Vibrazione del controller (pad tipo Xbox): colpi, rinculo, esplosioni.",
	],
	&[crate::opt_rows::OFF, crate::opt_rows::ON],
	DEFAULT_IDX,
	Cost::None,
	None,
);

/// The row value (0 Off, 1 On).
pub fn idx(o: &PcOptions) -> i32 {
	match o.extra_get(KEY).map(|v| v.trim().to_ascii_lowercase()).as_deref() {
		Some("on") => 1,
		Some("off") => 0,
		_ => DEFAULT_IDX,
	}
}

pub fn set(o: &mut PcOptions, v: i32) {
	let v = v.clamp(0, 1);
	o.extra_set(KEY, (v != DEFAULT_IDX).then(|| if v == 1 { "on" } else { "off" }.to_string()));
}

/// The motors as `[small, big]`.
pub fn motors_of(bytes: u64) -> [u8; 2] {
	[bytes as u8, (bytes >> 8) as u8]
}

/// The host stub: records the bytes (retail still runs: false).
fn act_direct(c: &mut Cpu) -> bool {
	let (port, slot, buf) = (c.g(4) as u32, c.g(5) as u32, c.g(6) as u32 & 0x01ff_ffff);
	let mut v = 0u64;
	for i in 0..6u32 {
		v |= (c.mem.rd8(buf + i) as u64) << (8 * i);
	}
	if port == 0 && slot == 0 {
		let n = CALLS.fetch_add(1, Ordering::Relaxed);
		if (n == 0 || n % 600 == 0) && std::env::var_os("RAC3_LOG").is_some() {
			eprintln!("rac3-play: SetActDirect call #{n} bytes {:02x?}", &v.to_le_bytes()[..6]);
		}
		let old = MOTORS.swap(v, Ordering::Relaxed);
		if old != v && std::env::var_os("RAC3_LOG").is_some() {
			eprintln!("rac3-play: SetActDirect port {port} slot {slot} bytes {:02x?} (small {}, big {})", &v.to_le_bytes()[..6], v as u8, (v >> 8) as u8);
		}
	}
	false
}

/// game.rs, once per field: installs the stub when it is missing (cold boot and state load) and feeds the engine.
pub fn tick(c: &mut Cpu) {
	if !c.stubs.contains_key(&ACT) {
		c.add_host_stub(ACT, "rc3 scePadSetActDirect (rumble)", SIG, act_direct);
	}
	let on = idx(&crate::options::get()) == 1;
	// The game only makes motor values while its own per-pad vibration flag is set (EE 0x1439fe + port, read by the code at 0x3dd358 (level
	// overlay), which writes bytes 0x188 / 0x189 of the pad struct); no PAL menu sets it [C], so the row sets it.
	c.mem.wr8(VIB_FLAG, on as u8);
	rac_engine::input::rumble::enable(on);
	// Test only (RAC3_RUMBLE_TEST=<field>): queue one effect in the game's own rumble list (16-byte entries at EE 0x1e1b80, read by 0x3dcf18) so the
	// game's generator, not this module, makes the motor values.
	if let Some(f) = std::env::var("RAC3_RUMBLE_TEST").ok().and_then(|v| v.parse::<u64>().ok()) {
		static N: AtomicU64 = AtomicU64::new(0);
		if N.fetch_add(1, Ordering::Relaxed) == f {
			for (i, b) in [1u8, 0, 0, 0, 0, 0, 90, 0, 0, 0, 20, 0, 20, 0, 0, 0].iter().enumerate() {
				c.mem.wr8(0x1e_1b80 + i as u32, *b);
			}
		}
	}
	let [small, big] = motors_of(MOTORS.load(Ordering::Relaxed));
	rac_engine::input::rumble::set(small != 0, big);
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn motors_split() {
		assert_eq!(motors_of(0x0000_ffff_0000_ff01), [1, 0xff]);
	}

	#[test]
	fn row_roundtrip() {
		let mut o = PcOptions::default();
		assert_eq!(idx(&o), DEFAULT_IDX);
		set(&mut o, 0);
		assert_eq!(idx(&o), 0);
		set(&mut o, 1);
		assert_eq!(idx(&o), 1);
	}
}
