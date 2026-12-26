//! Far rocks of our own stand in the ray geometry only (hit record: bit 11 set, bit 10 clear) and scenery.wgsl paints them, half see-through
//! from 16 m on. Where a map has them beside the way they hide the level's own cliffs, and the original has nothing there. On the maps the
//! pack names (`Looks::no_far_rocks`) they go when the map is read: picture, shadow and mirror. RAC_TUNE far_rocks=1: they stay.

/// `bytes`: the room file (header, corners, one record a face). The other faces keep their order.
pub(super) fn cut(level: usize, bytes: &mut Vec<u8>) {
	let all = bytes.len().saturating_sub(16) / 52;
	if !(crate::looks::get().no_far_rocks)(level) || crate::devtune::f32("far_rocks", 0.) > 0.5 {
		let far = bytes.get(16 + 36 * all..).map_or(0, |h| h.chunks_exact(16).filter(|r| r[13] & 0x0c == 0x08).count());
		if far > 0 { eprintln!("studio: map {level}: {far} of {all} faces of the ray geometry are far rocks of ours, they stay"); }
		return;
	}
	let left = strip(bytes);
	eprintln!("studio: map {level}: {} of {all} faces of the ray geometry are far rocks of ours, taken out", all - left);
}
/// The number of faces that stay.
fn strip(bytes: &mut Vec<u8>) -> usize {
	let n = bytes.len().saturating_sub(16) / 52;
	let far = |r: &[u8]| r[13] & 0x0c == 0x08;
	let keep = bytes.get(16 + 36 * n..).map_or(0, |h| h.chunks_exact(16).filter(|r| !far(r)).count());
	// A room of nothing else stays as it is.
	if keep == 0 || keep == n { return n; }
	let (p, h) = bytes[16..].split_at(36 * n);
	let mut out = Vec::with_capacity(16 + 52 * keep);
	out.extend_from_slice(&bytes[..8]);
	out.extend_from_slice(&(keep as u32).to_le_bytes());
	out.extend_from_slice(&bytes[12..16]);
	for (t, _) in p.chunks_exact(36).zip(h.chunks_exact(16)).filter(|(_, r)| !far(r)) { out.extend_from_slice(t); }
	for r in h.chunks_exact(16).filter(|r| !far(r)) { out.extend_from_slice(r); }
	*bytes = out;
	keep
}

#[cfg(test)]
mod tests {
	#[test]
	fn only_the_far_rocks_go() {
		let mut b = b"TRACER02".to_vec();
		b.extend_from_slice(&3u32.to_le_bytes());
		b.extend_from_slice(&[0; 4]);
		for f in 0..3u8 { b.extend_from_slice(&[f; 36]); }
		for w in [0u32, 2048 + 5, 3072] { b.extend_from_slice(&[0; 12]); b.extend_from_slice(&w.to_le_bytes()); }
		assert_eq!(super::strip(&mut b), 2);
		assert_eq!((b.len(), b[8], b[16], b[16 + 36]), (16 + 2 * 52, 2, 0, 2));
		assert_eq!(b[16 + 72 + 16 + 13], 0x0c);
	}
}
