//! [PC] [b23 P1] Find-out probe (env only, off by default): `RAC3_P1_PROBE=1` logs every change of the pause page records (page
//! record = {+0 active, +4 handler in level code, +0x18 = 1}) in level data to stderr as "p1: field F rec ADDR handler H act A", and the
//! stack top; `RAC3_P1_DUMPS=F1,F2,..` writes the console RAM before those fields to `<player dir>\p1dump\dF.ram`.
use std::collections::HashMap;
use std::sync::Mutex;

static LAST: Mutex<Option<HashMap<u32, (u32, u32)>>> = Mutex::new(None);

fn on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var_os("RAC3_P1_PROBE").is_some() || std::env::var_os("RAC3_P1_DUMPS").is_some())
}

pub fn field(ram: &[u8], field: u64) {
	if !on() {
		return;
	}
	if let Ok(v) = std::env::var("RAC3_P1_DUMPS") {
		if v.split(',').any(|f| f.trim().parse() == Ok(field)) {
			let dir = rac_engine::pcopts::player_dir().join("p1dump");
			let _ = std::fs::create_dir_all(&dir);
			let n = ram.len().min(32 << 20);
			let _ = std::fs::write(dir.join(format!("d{field}.ram")), &ram[..n]);
		}
	}
	if std::env::var_os("RAC3_P1_PROBE").is_none() {
		return;
	}
	let rd = |a: usize| ram.get(a..a + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
	let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
	let last = g.get_or_insert_with(HashMap::new);
	let (lo, hi) = (0x1d_0000usize, 0x28_0000usize);
	let mut a = lo;
	while a + 0x1c <= hi {
		let h = rd(a + 4);
		if rd(a + 0x18) == 1 && (0x40_0000..0x100_0000).contains(&h) && rd(a) <= 1 {
			let cur = (h, rd(a));
			if last.insert(a as u32, cur) != Some(cur) {
				eprintln!("p1: field {field} rec {a:#x} handler {h:#x} act {}", cur.1);
			}
		}
		a += 4;
	}
}
