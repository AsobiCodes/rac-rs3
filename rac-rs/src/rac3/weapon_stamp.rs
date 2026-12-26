//! [b13 W2] A content stamp of a RAM moby class (port of R&C2 `rac2\class_stamp.rs`, b49 U2b / b50 V2; rac3 never depends on rac2).
//! `scene::Reader` re-decoded a
//! class only when its TEX0 / mip words changed, so a weapon that shares those words with the one held before kept the old mesh.
//! The stamp hashes the class's packet table and a sample of each packet's VIF lists, so a different weapon never reads as the same
//! class; it is a sampled hash (cheap per field), identical for identical contents. Same header layout as R&C2 (word 0 packet table,
//! +4 high packet count, +6 metal count, +7 first metal) [C: R&C3 classes decode with `rc2::mobies::moby_class_ram`].


const MASK: u32 = 0x01ff_ffff;

fn mix(h: u64, x: u64) -> u64 {
	(h ^ x).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(23)
}

fn u32_at(ram: &[u8], a: usize) -> Option<u32> {
	ram.get(a..a + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn u16_at(ram: &[u8], a: usize) -> Option<u16> {
	ram.get(a..a + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

/// [b17 F, RV15 B m1] True when the GIF A+D register word at `a` names a texture register the game rewrites when it re-places a
/// model's texels in VRAM: TEX0_1 / TEX0_2 (0x06 / 0x07) or MIPTBP1_1..MIPTBP2_2 (0x34..0x37), with the register qword's upper
/// word zero (A+D layout: data 64 bits, then the register id in bits 0..7 of the next 64).
fn tex_reg(ram: &[u8], a: usize) -> bool {
	// [b18 F3, RV17 B n3] A+D pairs are qword aligned: the register word is the HIGH half of a qword (a % 16 == 8).
	a & 0xf == 8 && matches!(u32_at(ram, a), Some(0x06 | 0x07 | 0x34..=0x37)) && u32_at(ram, a + 4) == Some(0)
}

/// The word at `p` with the data of a texture A+D qword masked to 0: `p` is that data's low word (register at p + 8) or its high
/// word (register at p + 4). Those words are watched on their own (`scene::watched`); leaving them in the hash made a
/// texture-only move read as `changed` (the held weapon then drew one field with stale keys and bumped its model).
fn sample_word(ram: &[u8], p: usize) -> u64 {
	if tex_reg(ram, p + 8) || tex_reg(ram, p + 4) {
		return 0;
	}
	u32_at(ram, p).unwrap_or(0) as u64
}

/// Hash of the 16 bytes at `p`, texture A+D data words masked (`sample_word`).
fn mix_qw(h: u64, ram: &[u8], p: usize) -> u64 {
	let lo = sample_word(ram, p) | sample_word(ram, p + 4) << 32;
	let hi = sample_word(ram, p + 8) | sample_word(ram, p + 12) << 32;
	mix(mix(h, lo), hi)
}

/// Hash of `qw` quad words at `at`, 16 bytes of every 32 (the lists are static class data; the AD TEX0 / MIPTBP words the game
/// rewrites are watched on their own by `scene::watched` and masked here, so a change in a sample means other contents).
fn list_hash(ram: &[u8], at: usize, qw: usize, mut h: u64) -> u64 {
	let len = qw.min(4096) * 16;
	if at == 0 || at.checked_add(len).is_none_or(|e| e > ram.len()) {
		return mix(h, 0xdead);
	}
	h = mix(h, len as u64);
	let mut o = 0;
	while o < len {
		h = mix_qw(h, ram, at + o);
		o += 32;
	}
	// The last quad word too (a list that differs only in its tail).
	if len >= 16 {
		h = mix_qw(h, ram, at + len - 16);
	}
	h
}

/// The stamp of the class at `hdr` (RAM address): header counts, the packet table (16-byte rows: list pointer + quad words, second
/// list pointer + quad words) and a sample of every list.
pub fn stamp(ram: &[u8], hdr: u32) -> u64 {
	let hdr = hdr as usize;
	let mut h = 0xcbf2_9ce4_8422_2325u64;
	let Some(t) = u32_at(ram, hdr).map(|p| (p & MASK) as usize) else { return h };
	let (high, metal, first_metal) = (ram.get(hdr + 4).copied().unwrap_or(0) as usize, ram.get(hdr + 6).copied().unwrap_or(0) as usize, ram.get(hdr + 7).copied().unwrap_or(0) as usize);
	h = mix(mix(mix(h, high as u64), metal as u64), first_metal as u64);
	h = ram.get(hdr + 8..hdr + 0x48).map_or(h, |b| b.chunks(8).fold(h, |h, c| mix(h, u64::from_le_bytes(c.try_into().unwrap_or_default()))));
	let n = (if metal > 0 { high.max(first_metal + metal) } else { high }).min(96);
	// [b36 WX] Every list start of the table: a list never runs into the next one
	let mut starts: Vec<usize> = (0..n).flat_map(|k| [0usize, 8].map(|f| u32_at(ram, t + k * 16 + f).map_or(0, |p| (p & MASK) as usize))).filter(|&p| p != 0).collect();
	starts.sort_unstable();
	for k in 0..n {
		let e = t + k * 16;
		let Some(row) = ram.get(e..e + 16) else { break };
		h = row.chunks(8).fold(h, |h, c| mix(h, u64::from_le_bytes(c.try_into().unwrap_or_default())));
		for f in [0usize, 8] {
			let p = u32_at(ram, e + f).map_or(0, |p| (p & MASK) as usize);
			h = list_hash(ram, p, list_qw(ram, e, f, p, &starts), h);
		}
	}
	h
}

/// [b36 WX] Quad words of the list at `p` (row `e`, field `f` of the packet table). `f` = 0: the VIF list, its count in the row
/// (u16 at +4).
/// [P89 SWITCH] Its length is the row's byte +12 (quad words). The length was worked out from the table's own header (u16 layout),
/// which a METAL table does not have (u32 count, then 16 bytes a vertex): the last table of a class with metal packets was read
/// 6 KB too far. For the Nitro Eruptor (table 0x192bf0, true end 0x1a1ce0) that reached 0x1a3440, over the game's live words
/// from 0x1a30f8 on: its stamp never stood still and the gun held before stayed [C 4 saves of it, our notes].
/// Both end at the next list start above `p` at the latest.
fn list_qw(ram: &[u8], e: usize, f: usize, p: usize, starts: &[usize]) -> usize {
	let qw = if f == 0 {
		u16_at(ram, e + 4).unwrap_or(0) as usize
	} else {
		ram.get(e + 12).copied().unwrap_or(0) as usize
	};
	match starts.iter().find(|&&s| s > p) {
		Some(&s) => qw.min((s - p) / 16),
		None => qw,
	}
}

/// [P89 SWITCH] The state of a class that belongs to the picture of `field`. `before` = (the first field with the state after it,
/// the state it replaced), oldest first: the window shows a field or two behind the game, and a new gun must not meet the joints
/// of the gun held before.
pub fn in_step<'a, T>(newest: &'a T, before: &'a [(u64, T)], field: u64, same_class: impl Fn(&T) -> bool) -> &'a T {
	before.iter().find(|(from, old)| *from > field && same_class(old)).map_or(newest, |b| &b.1)
}

/// [b50 V2] Debounce of a changed stamp. `stored` = the stamp at the last decode, `pending` = a different stamp seen before as
/// (stamp, field first seen), `stamp` = this call's, `field` = this call's field. Returns `(same, pending)`: `same` true = treat the
/// class as unchanged (do not decode for the stamp); false = decode (the same new stamp was seen in two different fields). A stamp
/// equal to the stored one clears the pending one (A, B, A never decodes); a stamp that differs from the pending one restarts it
/// (a model still streaming in never decodes). Cost bound: at most one decode per stable new stamp.
pub fn debounce(stored: u64, pending: Option<(u64, u64)>, stamp: u64, field: u64) -> (bool, Option<(u64, u64)>) {
	if stamp == stored {
		return (true, None);
	}
	match pending {
		Some((s, f)) if s == stamp => (field <= f, pending),
		_ => (true, Some((stamp, field))),
	}
}

/// [P89 SWITCH] Fields a class of another shape may go on changing before it is taken as it is.
pub const LIMIT: u64 = 8;

/// [P89 SWITCH] What tells one weapon from another without its contents: the packet counts and the packet table (where every list
/// lies, how long it is). Only asked for while the stamp differs from the stored one.
pub fn shape(ram: &[u8], hdr: u32) -> u64 {
	let hdr = hdr as usize;
	let h = mix(0xcbf2_9ce4_8422_2325, u32_at(ram, hdr).unwrap_or(0) as u64);
	let h = mix(h, u32_at(ram, hdr + 4).unwrap_or(0) as u64);
	let at = |i: usize| ram.get(hdr + i).copied().unwrap_or(0) as usize;
	let (t, rows) = ((u32_at(ram, hdr).unwrap_or(0) & MASK) as usize, if at(6) > 0 { at(4).max(at(7) + at(6)) } else { at(4) }.min(96));
	ram.get(t..t + rows * 16).map_or(h, |b| b.chunks_exact(8).fold(h, |h, c| mix(h, u64::from_le_bytes(c.try_into().unwrap_or_default()))))
}

/// [P89 SWITCH] One unit's stamp and shape at its last decode, and what is waited for.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
	pub stamp: u64,
	shape: u64,
	/// `debounce`'s pending stamp.
	pending: Option<(u64, u64)>,
	/// Another shape than the decoded one, and the field it was first seen.
	other: Option<(u64, u64)>,
}

impl Seen {
	pub fn new(stamp: u64, shape: u64) -> Seen {
		Seen { stamp, shape, pending: None, other: None }
	}

	/// `debounce`, but a class of another shape is decoded after `LIMIT` fields at the latest, settled or not. Data that keeps
	/// moving under the decoded shape is the same weapon and never decodes. True = leave the class as it is.
	pub fn same(&mut self, stamp: u64, field: u64, shape: impl FnOnce() -> u64) -> bool {
		let (same, pending) = debounce(self.stamp, self.pending, stamp, field);
		self.pending = pending;
		if stamp == self.stamp {
			self.other = None;
			return true;
		}
		let s = shape();
		self.other = match self.other {
			_ if s == self.shape => None,
			Some(o) if o.0 == s => Some(o),
			_ => Some((s, field)),
		};
		same && self.other.is_none_or(|o| field.saturating_sub(o.1) < LIMIT)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// [P89 SWITCH] Fields (from 1 on) at which a unit decoded as (stamp 5, shape 1) decodes again.
	fn decodes(seq: &[(u64, u64)]) -> Vec<u64> {
		let (mut e, mut out) = (Seen::new(5, 1), vec![]);
		for (f, &(st, sh)) in (1u64..).zip(seq) {
			if !e.same(st, f, || sh) {
				e = Seen::new(st, sh);
				out.push(f);
			}
		}
		out
	}

	#[test]
	fn a_switch_decodes_in_its_second_field() {
		assert_eq!(decodes(&[(5, 1), (7, 2), (7, 2), (7, 2)]), vec![3]);
	}

	#[test]
	fn a_weapon_whose_data_never_rests_is_taken_once() {
		let seq: Vec<_> = (0..200).map(|i| (100 + i, 2)).collect();
		assert_eq!(decodes(&seq), vec![1 + LIMIT]);
	}

	#[test]
	fn moving_data_of_the_same_weapon_never_decodes() {
		let seq: Vec<_> = (0..200).map(|i| (100 + i, 1)).collect();
		assert!(decodes(&seq).is_empty());
	}

	#[test]
	fn a_copy_in_progress_is_not_shown() {
		// The table comes first, the lists follow for four fields: one decode, of the finished data.
		assert_eq!(decodes(&[(5, 1), (10, 2), (11, 2), (12, 2), (13, 2), (13, 2), (13, 2)]), vec![6]);
		// The table itself still changes: its clock starts again.
		let seq: Vec<_> = (0..20).map(|i| (100 + i, 50 + i)).collect();
		assert!(decodes(&seq).is_empty());
	}

	#[test]
	fn a_step_back_to_the_decoded_weapon_forgets_the_other_one() {
		let mut seq: Vec<_> = (0..7).map(|i| (100 + i, 2)).collect();
		seq.push((5, 1));
		seq.extend((0..7).map(|i| (200 + i, 2)));
		assert!(decodes(&seq).is_empty());
	}

	/// A class of one near and one metal packet, the metal table last (as the Nitro Eruptor's), live words behind it.
	#[test]
	fn data_after_the_last_metal_table_is_not_contents() {
		let mut r = vec![0u8; 0x8000];
		r[0x100..0x108].copy_from_slice(&[0, 2, 0, 0, 1, 0, 1, 1]);
		for (k, (list, qw, tab, n)) in [(0x300u32, 2u8, 0x400u32, 9u8), (0x500, 2, 0x600, 0x61)].into_iter().enumerate() {
			let e = 0x200 + k * 16;
			r[e..e + 4].copy_from_slice(&list.to_le_bytes());
			r[e + 4] = qw;
			r[e + 8..e + 12].copy_from_slice(&tab.to_le_bytes());
			r[e + 12..e + 16].copy_from_slice(&[n, 0x24, 0x18, 0x60]);
		}
		// The Eruptor's last header: count 0x60, then 0x180, 0x3c0, 0x540. Read as u16 fields it gave 471 quad words.
		for (i, v) in [0x60u32, 0x180, 0x3c0, 0x540].into_iter().enumerate() {
			r[0x600 + i * 4..0x604 + i * 4].copy_from_slice(&v.to_le_bytes());
		}
		let (a, s) = (stamp(&r, 0x100), shape(&r, 0x100));
		for at in (0x600 + 0x61 * 16..0x600 + 471 * 16).step_by(4) {
			let mut live = r.clone();
			live[at] ^= 0x55;
			assert_eq!(stamp(&live, 0x100), a, "{at:#x} lies behind the table");
		}
		let mut own = r.clone();
		own[0x600 + 0x60 * 16] ^= 1; // its last vertex
		assert_ne!(stamp(&own, 0x100), a);
		assert_eq!(shape(&own, 0x100), s);
		own[0x21c] = 0x60; // a shorter table
		assert_ne!(shape(&own, 0x100), s);
	}

	/// One stamp per field fed to a unit (a decode makes the stored stamp the new one); returns the indexes that decoded.
	fn run(initial: u64, seq: &[u64]) -> Vec<usize> {
		let (mut stored, mut pending, mut out) = (initial, None, vec![]);
		for (i, &s) in seq.iter().enumerate() {
			let (same, p) = debounce(stored, pending, s, i as u64 + 1);
			pending = p;
			if !same {
				stored = s;
				pending = None;
				out.push(i);
			}
		}
		out
	}

	#[test]
	fn steady_never_decodes() {
		assert!(run(5, &[5; 20]).is_empty());
	}

	#[test]
	fn half_loaded_decodes_once_two_fields_after_it_settles() {
		let mut seq: Vec<u64> = (100..110).collect(); // 10 fields of a changing stamp
		seq.extend([7, 7, 7, 7]);
		assert_eq!(run(5, &seq), vec![11]); // 7 first seen at index 10, decoded at the next field
	}

	#[test]
	fn a_toggle_never_decodes_until_it_stays() {
		let mut seq: Vec<u64> = (0..12).map(|i| if i % 2 == 0 { 8 } else { 5 }).collect();
		assert!(run(5, &seq).is_empty());
		seq.extend([8, 8, 8]);
		assert_eq!(run(5, &seq), vec![13]);
		assert!(run(5, &[8, 5, 8, 5, 8, 5, 8]).is_empty());
	}

	#[test]
	fn many_calls_in_one_field_do_not_confirm() {
		let (_, p) = debounce(5, None, 9, 3);
		assert!(debounce(5, p, 9, 3).0, "same field: still unconfirmed");
		assert!(!debounce(5, p, 9, 4).0);
	}

	#[test]
	fn a_stamp_equal_to_the_stored_one_clears_the_pending_one() {
		assert_eq!(debounce(5, Some((9, 1)), 5, 2), (true, None));
	}

	/// A tiny class: header at 0x100 with a table at 0x200 of one packet whose list sits at 0x300.
	fn class(fill: u8) -> Vec<u8> {
		let mut r = vec![0u8; 0x1000];
		r[0x100..0x104].copy_from_slice(&0x200u32.to_le_bytes());
		r[0x104] = 1;
		r[0x200..0x204].copy_from_slice(&0x300u32.to_le_bytes());
		r[0x204..0x206].copy_from_slice(&4u16.to_le_bytes());
		for b in &mut r[0x300..0x340] {
			*b = fill;
		}
		r
	}

	#[test]
	fn same_contents_same_stamp() {
		assert_eq!(stamp(&class(7), 0x100), stamp(&class(7), 0x100));
	}

	#[test]
	fn other_packet_contents_other_stamp_with_the_same_header_words() {
		let (a, mut b) = (class(7), class(7));
		b[0x328] ^= 0x55; // a different weapon's vertex data, same header
		assert_eq!(a[0x104..0x108], b[0x104..0x108]);
		assert_ne!(stamp(&a, 0x100), stamp(&b, 0x100));
	}

	#[test]
	fn a_tail_only_difference_changes_the_stamp() {
		let (a, mut b) = (class(7), class(7));
		b[0x33c] ^= 1;
		assert_ne!(stamp(&a, 0x100), stamp(&b, 0x100));
	}

	/// [b17 F, RV15 B m1] A texture-only move (new TEX0 / MIPTBP data in the list's A+D qwords; [b18 F3] register words only at qword alignment) keeps the
	/// stamp; other data next to them still changes it.
	#[test]
	fn texture_ad_words_are_not_contents() {
		for (base, reg) in [(0x300usize, 0x06u32), (0x310, 0x07), (0x320, 0x34), (0x330, 0x37)] {
			let mut a = class(7);
			a[base + 8..base + 12].copy_from_slice(&reg.to_le_bytes());
			a[base + 12..base + 16].copy_from_slice(&0u32.to_le_bytes());
			let mut b = a.clone();
			b[base..base + 8].copy_from_slice(&0x1234_5678_9abc_def0u64.to_le_bytes());
			assert_eq!(stamp(&a, 0x100), stamp(&b, 0x100), "reg {reg:#x} at {base:#x}");
			let mut c = a.clone();
			c[if base == 0x320 { 0x300 } else { 0x320 }] ^= 0x40; // another sampled qword: contents
			assert_ne!(stamp(&a, 0x100), stamp(&c, 0x100));
		}
		// Another register (TEX1 0x14) is contents.
		let mut a = class(7);
		a[0x308..0x310].copy_from_slice(&0x14u64.to_le_bytes());
		let mut b = a.clone();
		b[0x300] ^= 1;
		assert_ne!(stamp(&a, 0x100), stamp(&b, 0x100));
	}

	/// [b36 WX] The vertex table's row counts are no length: live data after the class (another field's game state) never
	/// changes the stamp; the table's own bytes still do.
	#[test]
	fn data_after_the_last_vertex_table_is_not_contents() {
		let mut r = vec![0u8; 0x20000];
		r[0x100..0x104].copy_from_slice(&0x200u32.to_le_bytes());
		r[0x104] = 1;
		r[0x200..0x204].copy_from_slice(&0x300u32.to_le_bytes());
		r[0x204..0x206].copy_from_slice(&2u16.to_le_bytes());
		r[0x208..0x20c].copy_from_slice(&0x400u32.to_le_bytes());
		r[0x20c..0x210].copy_from_slice(&[0x65, 0x24, 0x18, 0x60]); // vertex counts (as on level 2), not quad words
		// Vertex header: 0 transfers, 0 + 0 + 5 vertices, array at 0x10 -> 5 + 2 padding rows = 0x80 bytes.
		r[0x406..0x408].copy_from_slice(&5u16.to_le_bytes());
		r[0x40c..0x40e].copy_from_slice(&0x10u16.to_le_bytes());
		for b in &mut r[0x410..0x480] {
			*b = 9;
		}
		let a = stamp(&r, 0x100);
		let mut live = r.clone();
		live[0x4000] ^= 0x77; // the game's own data, 15 KB past the class
		live[0x1_0000] ^= 0x11;
		assert_eq!(stamp(&live, 0x100), a);
		let mut own = r.clone();
		own[0x460] ^= 1; // a vertex of the table
		assert_ne!(stamp(&own, 0x100), a);
	}

	#[test]
	fn a_picture_gets_the_gun_of_its_own_field() {
		// Unit 1: gun a until field 10, b until 12, then c. Unit 2 changed at 11.
		let before = [(10, (1, 'a')), (11, (2, 'x')), (12, (1, 'b'))];
		let at = |f| in_step(&(1, 'c'), &before, f, |o| o.0 == 1).1;
		assert_eq!([8, 9, 10, 11, 12, 13].map(at), ['a', 'a', 'b', 'b', 'c', 'c']);
		assert_eq!(in_step(&(3, 'n'), &before, 0, |o| o.0 == 3).1, 'n', "a class that never changed");
	}

	#[test]
	fn pointers_outside_ram_do_not_panic() {
		let mut r = class(1);
		r[0x200..0x204].copy_from_slice(&0x01ff_fff0u32.to_le_bytes());
		let _ = stamp(&r, 0x100);
		let _ = stamp(&r, 0x2000);
	}
}
