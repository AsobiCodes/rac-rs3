//! [PC] [b30 LS] OpenRAC "Ammo Max" for R&C3, behind the row "Ammo Max" (default Off = nothing touched): every field, each owned ammo
//! weapon is topped up to its maximum. Addresses are the ones debug_keys.rs proved: ammo u32 0x1427f0 + 4 * item, maximum from the
//! current upgrade record. Ammo Max and debug F8 share the same inventory checks. The first use latches the
//! achievements cheat flag (like Debug mode). `RAC3_AMMOMAX=1` forces it on for runs. Lock Strafe: not done (no strafe address known).
pub const KEY: &str = "ammomax";
const AMMO: usize = 0x14_27f0;
const LEVEL: usize = 0x1d_545c;

use crate::modern2_grid as grid;

use rac_engine::scan_gate::{Source, TableCache};

#[derive(Default)]
struct Cache(TableCache);

impl Cache {
    fn resolve(&mut self, ram: &[u8], field: u64, shop: Option<crate::vendor_native::Site>) -> Option<u32> {
        let source = match shop {
            None => Source::Scan,
            Some(s) if crate::vendor_native::decode(ram, s.handler) == Some(s) => Source::Address(s.items),
            Some(_) => Source::Loading,
        };
        self.0.resolve(rd(ram, LEVEL), field, source,
            |t| grid::refill_table_ok(ram, t), || grid::find_table(ram))
    }
}

pub fn on(o: &rac_engine::pcopts::PcOptions) -> bool {
	std::env::var_os("RAC3_AMMOMAX").is_some_and(|v| v != "0") || o.extra_get(KEY).is_some_and(|v| v.trim().eq_ignore_ascii_case("on"))
}

fn rd(ram: &[u8], a: usize) -> u32 {
	ram.get(a..a + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub(crate) fn item_table(ram: &[u8], field: u64) -> Option<u32> {
	static CACHE: std::sync::LazyLock<std::sync::Mutex<Cache>> = std::sync::LazyLock::new(Default::default);
	let shop = crate::vendor_native::current();
	CACHE.lock().unwrap_or_else(|e| e.into_inner()).resolve(ram, field, shop)
}

pub(crate) fn capacities(ram: &[u8], field: u64) -> Vec<(u32, u32)> {
	let Some(t) = item_table(ram, field) else { return Vec::new() };
	checked_slots(ram, t)
}

fn checked_slots(ram: &[u8], table: u32) -> Vec<(u32, u32)> {
	grid::owned_weapons(ram, table).into_iter()
		.filter_map(|item| grid::refill_capacity(ram, table, item).map(|cap| (item, cap)))
		.collect()
}

/// Correct the saturated u16 written by the old refill path on a now-verified
/// finite slot. Leave other bonus ammo and the u32 infinite sentinel alone.
fn plan(ram: &[u8], slots: Vec<(u32, u32)>) -> Vec<(u32, u32, u32)> {
	slots.into_iter().filter_map(|(item, cap)| {
		let now = rd(ram, AMMO + 4 * item as usize);
		(now < cap || now == u32::from(u16::MAX)).then_some((item, now, cap))
	}).collect()
}

pub fn field(ram: &mut [u8], field: u64) {
	if on(&crate::options::get()) {
		top_up(ram, field, false);
	}
}

pub(crate) fn top_up(ram: &mut [u8], field: u64, debug: bool) {
	if ram.len() < 0x1e_0000 { return; }
	for (item, now, max) in plan(ram, capacities(ram, field)) {
		let a = AMMO + 4 * item as usize;
		ram[a..a + 4].copy_from_slice(&max.to_le_bytes());
		if debug {
			eprintln!("rac3-debug: ammo: item {item:#x} {now} -> {max} at field {field}");
		} else {
			rac_engine::achievements::note_cheats_why(true, false, rac_engine::achievements::CheatCause::AmmoMax);
			eprintln!("rac3-ls: ammo max: item {item:#x} {now} -> {max} at field {field}");
		}
	}
}

#[cfg(test)]
mod tests;
