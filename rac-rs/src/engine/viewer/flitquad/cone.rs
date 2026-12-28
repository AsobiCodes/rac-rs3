//! The search takes all four taps. When its clamped cone also serves
//! as the filter, the ordinary filter needs just taps 0 and 3. Preserve
//! their sum separately, including the original averaging order.
use super::{CALLS, CONE, CONE_RET, TAP_SKIP, once};

pub(super) fn source(src: &str) -> Option<String> {
	if !crate::viewer::sunshadow::omni_mom::fire_mips() { return None; }
	let start = src.find(CONE.1)?;
	let end = start + src[start..].find("\n}")?;
	let body = &src[start..end];
	if !body.contains(TAP_SKIP) || !src.contains(CALLS[0].1) { return None; }
	let cone = once(body, CONE.1, &CONE.1.replace("-> vec2<f32>", "-> vec3<f32>"))?;
	let cone = once(&cone, "var acc = vec2<f32>(0.0);",
		"var acc = vec2<f32>(0.0); var fls_diagonal = 0.0;")?;
	let cone = once(&cone, "acc += fls_ham(m, zf, b.w);", r#"let fls_sample = fls_ham(m, zf, b.w);
		acc += fls_sample;
		if (i == 0u || i == 3u) { fls_diagonal += fls_sample.x; }"#)?;
	let cone = once(&cone, CONE_RET.1,
		"return vec3<f32>(acc * select(0.25, 0.5, two), fls_diagonal * 0.5);")?;
	let src = once(src, body, &cone)?;
	// A genuine branch keeps the second texture lookup out of equal
	// cones. Debug -2 uses all four taps on both paths.
	once(&src, CALLS[1].1, r#"let fls_two = u.flit[FLIT_SHAPE].y > -1.5;
	var fls_blocked = select(bs.x, bs.z, fls_two);
	if (phi != cs) {
		fls_blocked = fls_cone(k, r, phi, fls_two).x;
	}
	let lit = 1.0 - fls_blocked;"#)
}
