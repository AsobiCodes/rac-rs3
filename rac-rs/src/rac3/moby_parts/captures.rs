//! Private B46 RAM fixture, supplied at test time. The expected packet
//! counts and signatures come from a separate walk of the VIF UNPACKs.
use super::{key, range, units};
use crate::{addrs_moby, scene::index_keys_of};
use rac_formats::rc2::mobies::index_lists_part;

fn fingerprint(bytes: impl Iterator<Item = u8>) -> u64 {
	bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// In these two recorded tables only, all base packets come first and
/// each consecutive part has its near packets immediately followed by
/// its far packets. Read the full table without the part-range lookup.
fn check_model(ram: &[u8], hdr: u32, base: usize, counts: &[(usize, usize)], digest: u64) {
	let total = base + counts.iter().map(|&(n, f)| n + f).sum::<usize>();
	let packets: Vec<_> = index_lists_part(ram, hdr as usize, 32, 0, total).unwrap().into_iter()
		.map(|(n, addr, bytes)| rac_engine::gsfull::orphan::key(n, addr, bytes.into_iter()))
		.collect();
	assert_eq!(packets.len(), total);
	assert_eq!(fingerprint(packets.iter().flat_map(|k| k.to_le_bytes())), digest, "VIF table {hdr:#x}");

	let check = |unit, expected: &[u64]| {
		let mut got = index_keys_of(ram, unit);
		let mut want = expected.to_vec();
		got.sort_unstable();
		want.sort_unstable();
		assert_eq!(got, want, "ownership for {unit:#x}");
	};
	check(hdr, &packets[..base]);
	let mut first = base;
	for (bit, &(near, far)) in counts.iter().enumerate() {
		let part = key(hdr, bit as u32);
		let mask = 1u16 << bit;
		let attached = units(ram, hdr, mask);
		let detached = units(ram, hdr, 0x8000 | mask);
		assert_eq!(attached, [hdr, part]);
		assert_eq!(detached, [part]);
		assert_eq!(range(ram, part), Some((first, near)), "only near geometry is uploaded");
		let end = first + near + far;
		check(attached[1], &packets[first..end]);
		check(detached[0], &packets[first..end]);
		first = end;
	}
}

#[test]
#[ignore = "set RAC3_PART_CAPTURE to the private B46 q9.ram file"]
fn b46_recorded_part_lods() {
	let path = std::env::var_os("RAC3_PART_CAPTURE").expect("set RAC3_PART_CAPTURE to b46/q9.ram");
	assert_eq!(std::fs::metadata(&path).unwrap().len(), 1 << 25);
	let ram = std::fs::read(path).unwrap();
	assert_eq!(fingerprint(ram.iter().copied()), 0x3b5d_bdc8_2415_67ff, "wrong B46 capture");

	// The capture contains an intact robot. Exercise its actual mask, then
	// simulate single-bit attachment and detachment on its real packet data.
	let rec = 0x01d5_5340;
	let hdr = addrs_moby::class_header(&ram, rec).unwrap();
	let mask = addrs_moby::part_mask(&ram, rec).unwrap();
	assert_eq!((hdr, mask), (0x0154_22c0, 0x07ff));
	let attached = std::iter::once(hdr).chain((0..11).map(|bit| key(hdr, bit))).collect::<Vec<_>>();
	assert_eq!(units(&ram, hdr, mask), attached);
	check_model(&ram, hdr, 68, &[
		(2, 1), (1, 1), (1, 1), (1, 1), (1, 1), (1, 1), (1, 1), (1, 1),
		(1, 1), (2, 1), (1, 1), (5, 2), (4, 4), (4, 4), (5, 2),
	], 0xbcfb_d885_abc2_fbe0);
	// A second model has three near-only parts and two multi-packet far LODs.
	check_model(&ram, 0x0177_5940, 19, &[
		(3, 1), (3, 1), (2, 1), (3, 1), (1, 1), (1, 2), (1, 1),
		(2, 1), (1, 2), (4, 1), (1, 1), (1, 0), (3, 0), (2, 0),
	], 0xe3e1_c8a6_a0e5_63f8);
}
