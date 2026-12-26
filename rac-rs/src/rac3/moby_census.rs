//! [b20 P, R3-11] Find-out census of the mobies the overlay draws at PS2 resolution instead of the native picture. With
//! `RAC3_MOBYCENSUS=N` every N-th field logs one line: the drawn units of the moby list, how many the window draws natively, and the
//! orphan runs (engine `gsfull::orphan`) since the last line, grouped by the class whose index lists hold the run's key, with the
//! reason the class is not native. Runs whose key is in no class of the list are "unmatched" (drawn by no table record the reader
//! takes: not drawn byte, a record outside the table, or packets the index-list walk does not reach). Off by default.

use crate::scene::{MobyRec, RamClass};
use std::collections::HashMap;
use std::sync::Arc;

/// Fields between two census lines (0 = off).
pub fn every() -> u64 {
	static N: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
	*N.get_or_init(|| {
		let n = std::env::var("RAC3_MOBYCENSUS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
		if n > 0 {
			rac_engine::gsfull::orphan::set_census(true);
		}
		n
	})
}

/// Why a drawn unit is not native.
fn reason(unit: u32, classes: &[Arc<RamClass>], failed: bool, built: &HashMap<u32, u32>) -> &'static str {
	let Some(c) = classes.iter().find(|c| c.hdr == unit) else { return if failed { "decode failed" } else { "not decoded" } };
	match built.get(&unit) {
		None if c.class.mesh.faces.is_empty() => "no faces",
		None => "not built",
		Some(&m) if m != c.model => "old model",
		Some(_) => "native",
	}
}

/// One census line (called by `scene::Reader::field` after the native set went to the engine).
#[allow(clippy::too_many_arguments)]
pub fn field(ram: &[u8], level: u64, field: u64, list: &[MobyRec], classes: &[Arc<RamClass>], keys: &HashMap<u32, Vec<u64>>, failed: &dyn Fn(u32) -> bool, built: &HashMap<u32, u32>) {
	let n = every();
	if n == 0 || field % n != 0 {
		return;
	}
	let runs = rac_engine::gsfull::orphan::take_census();
	let mut owner: HashMap<u64, u32> = HashMap::new();
	let mut units: Vec<u32> = list.iter().map(|m| m.class).collect();
	units.sort_unstable();
	units.dedup();
	for &u in &units {
		let k = keys.get(&u).cloned().unwrap_or_else(|| crate::scene::index_keys_of(ram, u));
		for x in k {
			owner.entry(x).or_insert(u);
		}
	}
	let native = units.iter().filter(|&&u| reason(u, classes, failed(u), built) == "native").count();
	let mut by: HashMap<u32, usize> = HashMap::new();
	let mut unmatched: HashMap<u64, usize> = HashMap::new();
	for k in &runs {
		match owner.get(k) {
			Some(&u) => *by.entry(u).or_default() += 1,
			None => *unmatched.entry(*k).or_default() += 1,
		}
	}
	let id = |u: u32| list.iter().find(|m| m.class == u).and_then(|m| crate::addrs_moby::class_id(ram, m.addr)).unwrap_or(0xffff);
	let mut rows: Vec<String> = by.iter().map(|(&u, &r)| format!("{u:#x} id {:#x} {} runs {r}", id(u), reason(u, classes, failed(u), built))).collect();
	rows.sort();
	// The units that are not native this field, whether or not a run of theirs reached the overlay yet.
	let mut off: Vec<String> = units.iter().filter(|&&u| reason(u, classes, failed(u), built) != "native").map(|&u| format!("{u:#x} id {:#x} {}", id(u), reason(u, classes, failed(u), built))).collect();
	off.sort();
	let mut um: Vec<(u64, usize)> = unmatched.into_iter().collect();
	um.sort_by(|a, b| b.1.cmp(&a.1));
	eprintln!(
		"rac3: moby census: level {level} field {field}: units {} native {native}; overlay runs {} over {n} fields: by class [{}], unmatched {} runs in {} keys {:x?}; not native [{}]",
		units.len(), runs.len(), rows.join("; "), um.iter().map(|x| x.1).sum::<usize>(), um.len(), &um[..um.len().min(8)], off.join("; ")
	);
}
