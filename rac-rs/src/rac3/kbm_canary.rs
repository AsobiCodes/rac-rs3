//! [PC] [b22 K2] Dev proof that nothing but `kbm_prompts` writes its string pool (EE RAM 0xA0000..0xB0000), R&C2's
//! `RAC2_PROMPT_CANARY` in another form: `RAC3_PROMPT_CANARY=1`. The rest of the zero area (0x80000..0xA0000, 0xB0000..0x100000, zero in
//! all 74 R&C3 dumps) is filled with 0xA5 once; the pool range is snapshotted after the prompts' own work each field. At the start of
//! the next field (the game ran in between) every byte of all three ranges must equal what was left: a change is the GAME's write
//! (or a state load) and is logged (first 8 bytes, then a count every 200 fields). Nothing is repaired.
use ee_oracle::mem::Mem;
use std::sync::{Mutex, OnceLock};

const POOL: std::ops::Range<u32> = 0xA0000..0xB0000;
const FILL: [std::ops::Range<u32>; 2] = [0x80000..0xA0000, 0xB0000..0x100000];

#[derive(Default)]
struct Snap {
	pool: Vec<u8>,
	fill: Vec<u8>,
	bad: u32,
	armed: bool,
}

static SNAP: Mutex<Option<Snap>> = Mutex::new(None);

fn on() -> bool {
	static ON: OnceLock<bool> = OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_PROMPT_CANARY").is_ok_and(|v| v == "1"))
}

fn grab(mem: &mut Mem, r: &std::ops::Range<u32>) -> Vec<u8> {
	r.clone().map(|a| mem.rd8(a)).collect()
}

/// Before the prompts' work of this field: compare with the snapshot taken after the last field's.
pub fn before(mem: &mut Mem, field: u64) {
	if !on() {
		return;
	}
	let mut g = SNAP.lock().unwrap_or_else(|e| e.into_inner());
	let s = g.get_or_insert_with(Snap::default);
	if !s.armed {
		for r in &FILL {
			for a in r.clone() {
				mem.wr8(a, 0xa5);
			}
		}
		eprintln!("rac3-play: canary armed {:#x}..{:#x} (pool) and the zero area around it at field {field}", POOL.start, POOL.end);
		return;
	}
	let mut diffs = Vec::new();
	let ranges = [(POOL, &s.pool), (FILL[0].start..FILL[1].end, &s.fill)];
	for (r, old) in &ranges {
		let skip = |a: u32| r.start == FILL[0].start && POOL.contains(&a);
		for (i, a) in r.clone().enumerate() {
			if !skip(a) && mem.rd8(a) != old[i] {
				diffs.push((a, old[i], mem.rd8(a)));
			}
		}
	}
	s.bad += diffs.len() as u32;
	for (a, was, now) in diffs.iter().take(8) {
		eprintln!("rac3-play: canary: byte {a:#x} {was:#04x} -> {now:#04x} before field {field}");
	}
	if field % 200 == 0 {
		eprintln!("rac3-play: canary: {} changed bytes so far, field {field}", s.bad);
	}
}

/// After the prompts' work of this field: the snapshot of what is left.
pub fn after(mem: &mut Mem) {
	if !on() {
		return;
	}
	let mut g = SNAP.lock().unwrap_or_else(|e| e.into_inner());
	let Some(s) = g.as_mut() else { return };
	s.pool = grab(mem, &POOL);
	s.fill = grab(mem, &(FILL[0].start..FILL[1].end));
	s.armed = true;
}
