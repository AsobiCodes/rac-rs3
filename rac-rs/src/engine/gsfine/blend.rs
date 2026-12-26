//! The GS pixel rules as the graphics card can do them: which passes a run of prims needs, how the card blends it, and when only the
//! shader itself can (reading a copy of the target: destination alpha, single bits of the write mask, wrapping colours).
use super::stream::FCtx;

/// Which pixels of the alpha test a pass draws: all, those that pass, those that fail.
pub const ALL: u32 = 0;
pub const PASS: u32 = 1;
pub const FAIL: u32 = 2;

/// How the card puts source and target together.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Mix {
	/// No blending.
	Put,
	/// colour0 + target * colour1.
	Add,
	/// colour0 - target * colour1.
	Sub,
	/// target * colour1 - colour0.
	RevSub,
	/// target * colour0 + target * colour1 (a brightening above 1).
	Scale,
	/// The shader blends on a copy of the target.
	Shader,
}

/// What of a pipeline changes from draw to draw.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
	pub mix: Mix,
	/// ColorWrites bits.
	pub mask: u32,
	/// 0 never, 1 always, 2 >=, 3 > (ZTST).
	pub ztst: u32,
	pub zwrite: bool,
	/// The pixel shader throws pixels away (alpha test).
	pub cut: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Pass {
	pub key: Key,
	pub pick: u32,
}

/// The sign of source and target in (A - B) * C + D: s1, sD, d1, dD.
pub fn signs(alpha: u64) -> (i32, i32, i32, i32) {
	let f = |k: u32| (alpha >> k & 3) as u32;
	let (a, b, d) = (f(0), f(2), f(6));
	let is = |x: u32, y: u32| (x == y) as i32;
	(is(a, 0) - is(b, 0), is(d, 0), is(a, 1) - is(b, 1), is(d, 1))
}

fn mix(cx: &FCtx) -> Mix {
	if !cx.abe() {
		return Mix::Put;
	}
	let (s1, sd, d1, dd) = signs(cx.alpha);
	let c = cx.alpha >> 4 & 3;
	if s1 == 0 && d1 == 0 && dd == 0 && sd == 1 {
		return Mix::Put;
	}
	if (c == 1 && cx.fpsm != 1 && (s1 != 0 || d1 != 0)) || cx.bits & 4 == 0 {
		return Mix::Shader;
	}
	if s1 == 0 && sd == 0 {
		Mix::Scale
	} else if s1 < 0 && sd == 0 {
		Mix::RevSub
	} else if d1 < 0 && dd == 0 {
		Mix::Sub
	} else {
		Mix::Add
	}
}

/// The card's colour mask for FBMSK, None = single bits are masked.
fn mask(cx: &FCtx) -> Option<u32> {
	let mut m = 0;
	for k in 0..4u32 {
		let b = cx.fbmsk >> (8 * k) & 0xff;
		// 16-bit frames keep 5 bits of a colour and 1 of the alpha.
		let all = if matches!(cx.fpsm, 2 | 10) { if k == 3 { 0x80 } else { 0xf8 } } else { 0xff };
		match b & all {
			0 => m |= 1 << k,
			x if x == all => {}
			_ => return None,
		}
	}
	Some(if cx.fpsm == 1 { m & 7 } else { m })
}

/// The passes of a run, in order; empty: it draws nothing.
pub fn passes(cx: &FCtx) -> Vec<Pass> {
	let t = cx.test;
	let zte = t >> 16 & 1 != 0;
	let ztst = if zte { (t >> 17 & 3) as u32 } else { 1 };
	if ztst == 0 {
		return Vec::new();
	}
	let zw = cx.zwrite != 0;
	let mut mx = mix(cx);
	let mut cm = mask(cx).unwrap_or_else(|| {
		mx = Mix::Shader;
		if cx.fpsm == 1 { 7 } else { 15 }
	});
	if t >> 14 & 1 != 0 && cx.fpsm != 1 {
		mx = Mix::Shader; // DATE: the target's alpha decides
	}
	if cm == 0 || (cm == 8 && mx != Mix::Shader) {
		mx = Mix::Put; // alpha is never blended
	}
	if mx == Mix::Shader && cx.fpsm == 1 {
		cm &= 7;
	}
	let p = |pick: u32, zwrite: bool, mask: u32| Pass { key: Key { mix: if mask == 0 { Mix::Put } else { mx }, mask, ztst, zwrite, cut: pick != ALL || mx == Mix::Shader }, pick };
	let (ate, atst, afail) = (t & 1 != 0, t >> 1 & 7, t >> 12 & 3);
	let mut v = match (ate, atst, afail) {
		(false, ..) | (_, 1, _) => vec![p(ALL, zw, cm)],
		(_, 0, 0) => vec![],
		(_, 0, 1) => vec![p(ALL, false, cm)],
		(_, 0, 2) => vec![p(ALL, zw, 0)],
		(_, 0, _) => vec![p(ALL, false, cm & 7)],
		(_, _, 0) => vec![p(PASS, zw, cm)],
		(_, _, 1) if !zw => vec![p(ALL, false, cm)],
		(_, _, 1) => vec![p(PASS, zw, cm), p(FAIL, false, cm)],
		(_, _, 2) => vec![p(PASS, zw, cm), p(FAIL, zw, 0)],
		_ => vec![p(PASS, zw, cm), p(FAIL, false, cm & 7)],
	};
	v.retain(|p| p.key.mask != 0 || p.key.zwrite);
	v
}

#[cfg(test)]
mod tests {
	use super::*;

	fn cx(alpha: u64, test: u64) -> FCtx {
		FCtx { at: 0x40, alpha, test, zwrite: 1, bits: 4, ..Default::default() }
	}

	#[test]
	fn usual_blends_stay_on_the_card() {
		assert_eq!(mix(&cx(0x44, 0)), Mix::Add); // (Cs - Cd) * As + Cd
		assert_eq!(mix(&cx(0x48, 0)), Mix::Add); // Cs * As + Cd
		assert_eq!(mix(&cx(0x42, 0)), Mix::RevSub); // (0 - Cs) * As + Cd
		assert_eq!(mix(&cx(0x49, 0)), Mix::Scale); // Cd * As + Cd
		assert_eq!(mix(&cx(0x54, 0)), Mix::Shader); // Ad
	}

	#[test]
	fn a_test_that_never_passes_leaves_the_depth_alone() {
		let v = passes(&cx(0x44, 0x53001));
		assert_eq!((v.len(), v[0].pick, v[0].key.zwrite, v[0].key.ztst), (1, ALL, false, 2));
	}
}
