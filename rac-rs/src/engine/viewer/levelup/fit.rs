//! Keeps the weapon in its part of the picture: right of the card, inside the right, upper and lower edge. The clip's camera keeps its path;
//! where the pieces reach over, the picture is moved aside and, if that is not enough, taken from a little further off, softly.
use super::clip::{Clip, Scalar};
use super::pose;

/// The room for the weapon in the film's 16:9 picture (-1 to 1): left (the card ends at -0.44), right, up and down.
const LEFT: f32 = -0.43;
const RIGHT: f32 = 0.965;
const HIGH: f32 = 0.96;
/// Pictures the picture needs to give way.
const SOFT: usize = 24;

/// Per frame: how much smaller (1 = as the clip has it) and how far to the right.
#[derive(Clone, Debug)]
pub struct Fit {
	small: Scalar,
	aside: Scalar,
}

impl Fit {
	pub fn at(&self, f: f32) -> [f32; 2] {
		[self.small.at(f), self.aside.at(f)]
	}

	/// `hulls` = the outermost corners of every piece, `rise` = how far the weapon stands higher than in the clip.
	pub fn of(clip: &Clip, hulls: &[Vec<[f32; 3]>], rise: &[f32]) -> Self {
		let mut reach: Vec<[f32; 3]> = (0..clip.frames).map(|f| {
			let t = f as f32 / clip.fps;
			let (p, m) = (pose::at(clip, t), pose::view(clip, t, 16. / 9.).m);
			let up = rise.get(f).copied().unwrap_or(0.);
			let mut r = [f32::MAX, f32::MIN, 0.];
			for q in p.places.iter().zip(hulls).filter(|(m, _)| **m != pose::NONE).flat_map(|(m, h)| h.iter().map(|&q| pose::point(m, q))) {
				let q = [q[0], q[1], q[2] + up, 1.];
				let to = |k: usize| (0..4).map(|c| m[c][k] * q[c]).sum::<f32>();
				let (x, y, w) = (to(0), to(1), to(3).max(0.05));
				r = [r[0].min(x / w), r[1].max(x / w), r[2].max((y / w).abs())];
			}
			if r[0] > r[1] { [0., 0., 0.] } else { r }
		}).collect();
		let far = |r: &[[f32; 3]]| r.iter().fold([f32::MAX, f32::MIN, 0f32], |e, r| [e[0].min(r[0]), e[1].max(r[1]), e[2].max(r[2])]);
		let most = far(&reach);
		let near = |v: &[[f32; 3]], f: usize, n: usize| v[f.saturating_sub(n)..(f + n + 1).min(v.len())].to_vec();
		// First the widest of the neighbours, then their mean: never less than what is needed.
		reach = (0..reach.len()).map(|f| far(&near(&reach, f, SOFT))).collect();
		for _ in 0..2 {
			reach = (0..reach.len()).map(|f| near(&reach, f, SOFT / 2)).map(|v| std::array::from_fn(|k| v.iter().map(|r| r[k]).sum::<f32>() / v.len() as f32)).collect();
		}
		let both: Vec<[f32; 2]> = reach.iter().map(|&[lo, hi, high]| {
			let small = ((RIGHT - LEFT) / (hi - lo).max(0.01)).min(HIGH / high.max(0.01)).min(1.);
			// As little as brings it inside.
			(small, 0f32.max(LEFT - small * lo).min(RIGHT - small * hi)).into()
		}).collect();
		let (least, aside) = (both.iter().map(|b| b[0]).fold(1., f32::min), both.iter().map(|b| b[1]).fold(0f32, |e, x| if x.abs() > e.abs() { x } else { e }));
		eprintln!("levelup: the weapon reaches from {:.2} to {:.2}, {:.2} high; at most {:.0} % smaller, {aside:+.2} aside", most[0], most[1], most[2], 100. - 100. * least);
		Self { small: Scalar::new(both.iter().map(|b| b[0]).collect()), aside: Scalar::new(both.iter().map(|b| b[1]).collect()) }
	}
}
