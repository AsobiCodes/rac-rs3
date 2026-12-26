//! Prims as the card's triangles, and where they lie.
use super::stream::{FCtx, FVtx};
use bytemuck::{Pod, Zeroable};

/// A vertex of the fine picture: position in PS2 pixels, depth 0..1 (1 = nearest), S T Q in texels, colour, fog.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GV {
	pub p: [f32; 3],
	pub stq: [f32; 3],
	pub c: [u8; 4],
	pub f: f32,
}

/// x0, y0, x1, y1 in 1/16 PS2 pixel (end not inside).
pub type Box16 = [i32; 4];

pub fn meet(a: &Box16, b: &Box16) -> bool {
	a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

pub fn join(a: Box16, b: Box16) -> Box16 {
	[a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn at(cx: &FCtx, v: &FVtx) -> (i32, i32) {
	(v.x as i32 - cx.ofx, v.y as i32 - cx.ofy)
}

fn stq(cx: &FCtx, v: &FVtx) -> [f32; 3] {
	if cx.fst() {
		return [v.u as f32 / 16.0, v.v as f32 / 16.0, 1.0];
	}
	let (w, h) = cx.tsize();
	[v.s * w as f32, v.t * h as f32, v.q]
}

/// The box of a prim cut to the scissor, None: outside.
pub fn bounds(cx: &FCtx, ty: u32, v: &[FVtx; 3]) -> Option<Box16> {
	let n = match ty {
		0 => 1,
		1 | 2 | 6 => 2,
		_ => 3,
	};
	let mut b = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
	for p in &v[..n] {
		let (x, y) = at(cx, p);
		b = join(b, [x, y, x, y]);
	}
	if ty < 3 {
		b[2] += 24;
		b[3] += 24;
	}
	let s = [cx.sc[0] * 16, cx.sc[2] * 16, (cx.sc[1] + 1) * 16, (cx.sc[3] + 1) * 16];
	let b = [b[0].max(s[0]), b[1].max(s[1]), b[2].min(s[2]), b[3].min(s[3])];
	(b[0] < b[2] && b[1] < b[3]).then_some(b)
}

/// The texels a prim reads as a box in 1/16 texel (only without perspective worth the name: sprites and flat screen triangles).
pub fn reads(cx: &FCtx, ty: u32, v: &[FVtx; 3]) -> Box16 {
	let n = if ty == 6 { 2 } else { 3 };
	let mut b = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
	for p in &v[..n] {
		let t = stq(cx, p);
		let q = if t[2] == 0.0 { 1.0 } else { t[2] };
		let (x, y) = ((t[0] / q * 16.0) as i32, (t[1] / q * 16.0) as i32);
		b = join(b, [x, y, x, y]);
	}
	b
}

/// Do these prims lay a frame's texels pixel on pixel (a mask or a copy at its own place)? The whole pixels between texel and position:
/// the finer picture then reads the very sample, where the coordinates, exact to 1/16 pixel only, would fall on a neighbour's
/// [C: R&C3's shadow volumes multiply the frame's alpha by itself, texel = position + 0.5 to 0.56].
pub fn same_place(cx: &FCtx, prims: &[(u32, [FVtx; 3])]) -> Option<[i32; 2]> {
	let room = if cx.tex1 & 0x20 != 0 { 0.4..=0.6 } else { 0.02..=0.98 };
	let mut by = None;
	for (ty, v) in prims {
		let n = match ty {
			3..=5 => 3,
			6 => 2,
			_ => return None,
		};
		for p in &v[..n] {
			let ((x, y), t) = (at(cx, p), stq(cx, p));
			let q = if t[2] == 0.0 { 1.0 } else { t[2] };
			let d = [t[0] / q - x as f32 / 16.0, t[1] / q - y as f32 / 16.0];
			let w = [d[0].floor() as i32, d[1].floor() as i32];
			if !d.iter().all(|d| room.contains(&(d - d.floor()))) || *by.get_or_insert(w) != w {
				return None;
			}
		}
	}
	by
}

fn quad(out: &mut Vec<GV>, r: [f32; 4], z: f32, uv: [f32; 4], c: [u8; 4], f: f32) {
	let g = |x: usize, y: usize| GV { p: [r[x], r[y], z], stq: [uv[x], uv[y], 1.0], c, f };
	out.extend([g(0, 1), g(2, 1), g(0, 3), g(2, 1), g(2, 3), g(0, 3)]);
}

/// Appends the triangles of a prim. `whole`: the texture is a target read without filter, whose samples the prim must meet.
pub fn build(cx: &FCtx, ty: u32, v: &[FVtx; 3], whole: bool, out: &mut Vec<GV>) {
	let zs = 1.0 / (cx.zmax as f64 + 1.0);
	let z = |v: &FVtx| (v.z.min(cx.zmax) as f64 * zs) as f32;
	let px = |v: &FVtx| {
		let (x, y) = at(cx, v);
		(x as f32 / 16.0, y as f32 / 16.0)
	};
	match ty {
		3..=5 => {
			for p in v {
				let (x, y) = px(p);
				out.push(GV { p: [x, y, z(p)], stq: stq(cx, p), c: if cx.iip() { p.rgba } else { v[2].rgba }, f: p.f as f32 });
			}
		}
		6 => {
			let (a, b) = (&v[0], &v[1]);
			let ((ax, ay), (bx, by)) = (px(a), px(b));
			let flat = |v: &FVtx| {
				let t = stq(cx, v);
				let q = if t[2] == 0.0 { 1.0 } else { t[2] };
				[t[0] / q, t[1] / q]
			};
			let (mut ta, mut tb) = (flat(a), flat(b));
			if whole {
				for (k, (pa, pb)) in [(ax, bx), (ay, by)].into_iter().enumerate() {
					if pa != pb {
						let d = (tb[k] - ta[k]) / (pb - pa);
						let part = (ta[k] + (pa.min(pb).ceil() - pa) * d).rem_euclid(1.0);
						ta[k] -= part;
						tb[k] -= part;
					}
				}
			}
			// A sprite that ends inside the last pixel of the scissor fills that pixel, as the PS2's sample at its corner says.
			let end = [(cx.sc[1] + 1) as f32, (cx.sc[3] + 1) as f32];
			let (mut hi, mut far) = ([bx, by], tb);
			for (k, lo) in [ax, ay].into_iter().enumerate() {
				if hi[k] > lo && hi[k] < end[k] && hi[k] > end[k] - 1.0 {
					far[k] += (tb[k] - ta[k]) / (hi[k] - lo) * (end[k] - hi[k]);
					hi[k] = end[k];
				}
			}
			let ([bx, by], tb) = (hi, far);
			quad(out, [ax, ay, bx, by], z(b), [ta[0], ta[1], tb[0], tb[1]], b.rgba, b.f as f32);
		}
		0 => {
			let (x, y) = at(cx, &v[0]);
			let (x, y) = (((x + 8) >> 4) as f32, ((y + 8) >> 4) as f32);
			let t = stq(cx, &v[0]);
			let q = if t[2] == 0.0 { 1.0 } else { t[2] };
			quad(out, [x, y, x + 1.0, y + 1.0], z(&v[0]), [t[0] / q, t[1] / q, t[0] / q, t[1] / q], v[0].rgba, v[0].f as f32);
		}
		_ => {
			// A line one PS2 pixel thick.
			let ((mut ax, mut ay), (mut bx, mut by)) = (px(&v[0]), px(&v[1]));
			if ax == bx {
				(ax, bx) = (ax.round(), ax.round()); // an upright or level line fills whole PS2 pixels, as in the software GS
			} else if ay == by {
				(ay, by) = (ay.round(), ay.round());
			}
			let across = (bx - ax).abs() < (by - ay).abs();
			let g = |v: &FVtx, x: f32, y: f32, k: f32| GV { p: if across { [x + k, y, z(v)] } else { [x, y + k, z(v)] }, stq: stq(cx, v), c: v.rgba, f: v.f as f32 };
			let mut b = v[1];
			if !cx.iip() {
				b.rgba = v[1].rgba;
			}
			let mut a = v[0];
			if !cx.iip() {
				a.rgba = v[1].rgba;
			}
			out.extend([g(&a, ax, ay, 0.0), g(&b, bx, by, 0.0), g(&a, ax, ay, 1.0), g(&b, bx, by, 0.0), g(&b, bx, by, 1.0), g(&a, ax, ay, 1.0)]);
		}
	}
}

/// Do two prims cover a common spot? Boxes for sprites, the exact test for triangles (a shared edge is none).
pub fn cover(cx: &FCtx, a: &(u32, [FVtx; 3]), b: &(u32, [FVtx; 3])) -> bool {
	if !(3..=5).contains(&a.0) || !(3..=5).contains(&b.0) {
		return true;
	}
	let p = |t: &[FVtx; 3]| [at(cx, &t[0]), at(cx, &t[1]), at(cx, &t[2])].map(|p| (p.0 as i64, p.1 as i64));
	let (p, q) = (p(&a.1), p(&b.1));
	let apart = |t: &[(i64, i64); 3], o: &[(i64, i64); 3]| {
		(0..3).any(|k| {
			let (s, e, r) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
			let side = |c: (i64, i64)| (e.0 - s.0) * (c.1 - s.1) - (e.1 - s.1) * (c.0 - s.0);
			let own = side(r);
			own == 0 || o.iter().all(|&c| side(c) * own.signum() <= 0)
		})
	};
	!(apart(&p, &q) || apart(&q, &p))
}

/// Prims that each read their own spot of the target: in which round each one is drawn, so that it finds everything an earlier one that
/// covers it wrote. Prims of one round do not cover each other. None in `boxes`: nothing to draw.
pub fn rounds(cx: &FCtx, prims: &[(u32, [FVtx; 3])], boxes: &[Option<Box16>]) -> Vec<u32> {
	let mut r = vec![0u32; prims.len()];
	for k in 0..prims.len() {
		let Some(b) = &boxes[k] else { continue };
		let mut at = 0;
		for j in (0..k).rev() {
			if r[j] >= at && boxes[j].is_some_and(|o| meet(&o, b)) && cover(cx, &prims[j], &prims[k]) {
				at = r[j] + 1;
			}
		}
		r[k] = at;
	}
	r
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_prim_waits_only_for_what_it_covers() {
		let v = |x: u16, y: u16| FVtx { x, y, ..Default::default() };
		let t = |x: u16| (3, [v(x, 0), v(x + 160, 0), v(x, 160)]);
		let cx = FCtx::default();
		let p = [t(0), t(1000), t(16), t(1016), t(32), t(3000)];
		let b: Vec<_> = p.iter().map(|p| { let (x, y) = (p.1[0].x as i32, 0); Some([x, y, x + 160, 160]) }).collect();
		assert_eq!(rounds(&cx, &p, &b), [0, 0, 1, 1, 2, 0]);
	}

	#[test]
	fn neighbours_in_a_strip_do_not_cover_each_other() {
		let v = |x: u16, y: u16| FVtx { x, y, ..Default::default() };
		let cx = FCtx::default();
		let (a, b) = ((3, [v(0, 0), v(160, 0), v(0, 160)]), (3, [v(160, 0), v(0, 160), v(160, 160)]));
		assert!(!cover(&cx, &a, &b));
		assert!(cover(&cx, &a, &(3, [v(16, 16), v(64, 16), v(16, 64)])));
	}
}
