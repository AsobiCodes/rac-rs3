use super::*;

const SLOT: usize = 0x1425c0;
const OWNED: usize = 0x142ca0;
const TABLE: u32 = 0x200000;
const ITEM: usize = 0x10;
const ACTIVE: usize = 0xa0; // the upgrade need not be adjacent
const ROW: usize = TABLE as usize + 240 * ACTIVE;
const COUNT: usize = AMMO + 4 * ITEM;

fn set(ram: &mut [u8], addr: usize, n: u32) {
	ram[addr..addr + 4].copy_from_slice(&n.to_le_bytes());
}

fn sample() -> Vec<u8> {
	let mut r = vec![0u8; 0x210000];
	for id in [0x27, 0x2f, 0x37, 0x3f, 0x47, 0x4f, 0x77, 0x7f] {
		let addr = TABLE as usize + 240 * id;
		set(&mut r, addr, 1);
		set(&mut r, addr + 0x46, id as u32 + 1);
		set(&mut r, addr + 3 * 240, 0x301);
	}
	r[OWNED + ITEM] = 1;
	r[SLOT + ITEM] = ACTIVE as u8;
	let base = TABLE as usize + 240 * ITEM;
	set(&mut r, base, 1);
	set(&mut r, base + 0x46, ACTIVE as u32);
	set(&mut r, ROW, 0x101);
	set(&mut r, ROW + 0x84, 1);
	set(&mut r, ROW + 0x88, 15 << 16);
	r
}

#[test]
fn active_finite_slot_only() {
	let mut r = sample();
	assert!(grid::refill_table_ok(&r, TABLE));
	for (n, fill) in [(0, true), (14, true), (15, false), (16, false), (65535, true), (u32::MAX, false)] {
		set(&mut r, COUNT, n);
		let ops = plan(&r, checked_slots(&r, TABLE));
		if fill {
			assert_eq!(ops, [(ITEM as u32, n, 15)]);
		} else {
			assert!(ops.is_empty());
		}
	}
	for (addr, bad) in [(ROW + 0x88, 0xffff0000), (ROW + 0x88, 0), (ROW + 0x84, 0),
		(ROW, 0x201), (ROW, 0x100), (TABLE as usize + 240 * ITEM + 0x46, 0xa1),
		(SLOT + ITEM, 0), (OWNED + ITEM, 0)] {
		let mut bad_slot = sample();
		set(&mut bad_slot, addr, bad);
		assert!(checked_slots(&bad_slot, TABLE).is_empty(), "{addr:#x}");
	}
}

#[test]
fn reject_shifted_and_partial_tables() {
	let mut r = sample();
	let mut cache = Cache::default();
	assert_eq!(cache.resolve(&r, 1, None), Some(TABLE));
	set(&mut r, TABLE as usize + 240 * 0x27 + 0x46, 0x30);
	assert_eq!(cache.resolve(&r, 2, None), None);
	assert!(!grid::refill_table_ok(&r[..ROW / 2], TABLE));
}

#[test]
#[ignore = "requires local B46 vendor46, q8 and q9 RAM dumps"]
fn marcadia_ammo_capture() {
	let dir = std::path::PathBuf::from(std::env::var_os("RAC3_AMMO_CAPTURES").expect("set RAC3_AMMO_CAPTURES to b46"));
	const OLD: u32 = 0x2c31c0;
	const LIVE: u32 = 0x2c5f40;
	for (name, count) in [("vendor46.ram", 175), ("q8.ram", 65535), ("q9.ram", 65535)] {
		let r = std::fs::read(dir.join(name)).unwrap();
		assert_eq!(r.len(), 0x2000000);
		assert_eq!(rd(&r, LEVEL), 4);
		assert_eq!(r[SLOT + 0x2f], 0x30);
		// In the old top-up this candidate looked owned and ready to refill to 65535.
		// The obsolete slot still contains the original false maximum. The
		// grid now rejects that record before reading its capacity.
		assert_eq!(rd(&r, OLD as usize + 240 * 0x30 + 0x88) >> 16, 65535);
		assert_eq!(grid::cell_for(&r, OLD, None, 0x2f).ammo, None);
		assert_eq!(grid::cell_for(&r, LIVE, None, 0x2f).ammo, Some((count, 175)));
		assert!(!grid::refill_table_ok(&r, OLD));
		assert!(!grid::refill_table_ok(&r, LIVE + 8 * 240));
		let shop = crate::vendor_native::discover(&r).expect("live vendor signature");
		assert_eq!(shop.items, LIVE);
		for site in [None, Some(shop)] {
			let mut cache = Cache::default();
            assert_eq!(cache.0.resolve(4, 0, Source::Scan, |_| true, || Some(OLD)), Some(OLD));
			let t = cache.resolve(&r, 1, site).unwrap();
			assert_eq!(t, LIVE);
			let slots = checked_slots(&r, t);
			assert!(slots.contains(&(0x2f, 175)));
			let ops = plan(&r, slots);
			if count == 175 {
				assert!(ops.is_empty());
			} else {
				assert_eq!(ops, [(0x2f, 65535, 175)]);
			}
		}
	}
}
