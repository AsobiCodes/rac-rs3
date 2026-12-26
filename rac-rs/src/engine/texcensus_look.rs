//! What a picture is like: its real detail, its contrast, its colours.
use super::texcensus::Look;
use rac_formats::census::{self, T, Thumb};

pub(crate) fn none() -> Look {
	Look { id: 0, w: 0, h: 0, thumb: None, soft: Vec::new(), std: 0., dark: 0., colours: 0, chroma: 0. }
}

/// A picture that is packed for the card: only its size and content number.
pub(crate) fn packed(w: usize, h: usize, data: &[u8]) -> Look {
	let id = data.chunks(8).fold(0xcbf2_9ce4_8422_2325u64, |a, c| (a ^ c.iter().fold(0u64, |v, &b| v << 8 | u64::from(b))).wrapping_mul(0x100_0000_01b3));
	Look { id, w, h, std: 99., ..none() }
}

/// `disc`: compare as the disc has it. The pictures of the packet are square, whatever the original was.
pub(crate) fn look(w: usize, h: usize, px: &[[u8; 4]], _square: bool) -> Look {
	if w * h == 0 || px.len() != w * h {
		return none();
	}
	let y = |p: [u8; 4]| 0.3 * f32::from(p[0]) + 0.59 * f32::from(p[1]) + 0.11 * f32::from(p[2]);
	let n = px.len() as f32;
	let mean = px.iter().map(|&p| y(p)).sum::<f32>() / n;
	let std = (px.iter().map(|&p| (y(p) - mean).powi(2)).sum::<f32>() / n).sqrt();
	let dark = px.iter().filter(|&&p| y(p) < 12.).count() as f32 / n;
	let mut seen = vec![0u32; 4096];
	let mut chroma = 0f32;
	for p in px {
		seen[usize::from(p[0] >> 4) << 8 | usize::from(p[1] >> 4) << 4 | usize::from(p[2] >> 4)] += 1;
		chroma += f32::from(p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]));
	}
	let few = (px.len() / 400).max(1) as u32;
	Look { id: census::id(w, h, px), w, h, thumb: Some(census::thumb(w, h, px)), soft: soft(w, h, px, std, &y), std, dark, colours: seen.iter().filter(|&&c| c >= few).count(), chroma: chroma / n }
}

/// Halve and enlarge again: where that costs nothing, the picture holds no more detail than the smaller one.
fn soft(w: usize, h: usize, px: &[[u8; 4]], std: f32, y: &impl Fn([u8; 4]) -> f32) -> Vec<f32> {
	let first: Vec<f32> = px.iter().map(|&p| y(p)).collect();
	let (mut a, mut aw, mut ah) = (first.clone(), w, h);
	let mut out = Vec::new();
	while aw >= 8 && ah >= 8 && aw % 2 == 0 && ah % 2 == 0 {
		let (bw, bh) = (aw / 2, ah / 2);
		a = (0..bw * bh).map(|i| {
			let k = (i / bw) * 2 * aw + (i % bw) * 2;
			(a[k] + a[k + 1] + a[k + aw] + a[k + aw + 1]) * 0.25
		}).collect();
		(aw, ah) = (bw, bh);
		let k = (w / aw) as f32;
		let (sx, sy) = ((w / 200).max(1), (h / 200).max(1));
		let (mut e, mut n) = (0f32, 0f32);
		for r in (sy / 2..h).step_by(sy) {
			for c in (sx / 2..w).step_by(sx) {
				let (u, v) = ((c as f32 + 0.5) / k - 0.5, (r as f32 + 0.5) / k - 0.5);
				let (fu, fv) = (u - u.floor(), v - v.floor());
				let at = |dx: i32, dy: i32| a[(v.floor() as i32 + dy).rem_euclid(ah as i32) as usize * aw + (u.floor() as i32 + dx).rem_euclid(aw as i32) as usize];
				let s = (at(0, 0) * (1. - fu) + at(1, 0) * fu) * (1. - fv) + (at(0, 1) * (1. - fu) + at(1, 1) * fu) * fv;
				e += (s - first[r * w + c]).powi(2);
				n += 1.;
			}
		}
		out.push((e / n).sqrt() / std.max(0.5));
	}
	out
}

/// Brightness of a thumb without its mean and contrast. None: one colour.
pub(crate) fn level(t: &Thumb) -> Option<[f32; T * T]> {
	let mut v = t.map(|p| 0.3 * p[0] + 0.59 * p[1] + 0.11 * p[2]);
	let mean = v.iter().sum::<f32>() / v.len() as f32;
	v.iter_mut().for_each(|x| *x -= mean);
	let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
	if len < 16. * 1.5 {
		return None;
	}
	v.iter_mut().for_each(|x| *x /= len);
	Some(v)
}

pub(crate) fn corr(a: &[f32; T * T], b: &[f32; T * T]) -> f32 {
	a.iter().zip(b).map(|(x, y)| x * y).sum()
}
