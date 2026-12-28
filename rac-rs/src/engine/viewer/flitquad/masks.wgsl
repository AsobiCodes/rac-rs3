// flitquad/masks.rs packs two finite, integral halves per map into
// the unused last light. A full or unmarked list keeps every lookup.
fn flq_required(q: u32, lo: vec4<f32>, hi: vec4<f32>) -> u32 {
	if (!(hi.w < 0.0)) { return 0xffffffffu; }
	let upper = select(hi[q], -hi.w - 1.0, q == 3u);
	return u32(lo[q]) | (u32(upper) << 16u);
}

fn flq_read(q: u32, w: vec3<f32>, n: vec3<f32>, has_n: bool, mq: u32, lo: vec4<f32>, hi: vec4<f32>) -> f32 {
	if ((mq & flq_required(q, lo, hi)) != 0u) {
		return flit_shadow(q, w, n, has_n);
	}
	// Preserve the existing not-read sentinel and return to the common
	// ballot and broadcasts even when only some lanes did a lookup.
	return -1.0;
}
