//! What a body's page covers, as far as the split into glass and solid faces depends on it, and which pages an answer was given for.
//! A full page and a cut-out both stay in the solid packet; the cut-out's page is marked there, so that nothing is drawn in its holes.
/// No texel above this is solid: the same bound as `Scene::blend_only`.
pub(super) const SOLID: u8 = 250;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::viewer::studio::winner) enum Cover {
	/// Not there yet: a passing state.
	Missing,
	/// Some texel is solid, or the page is empty: an empty page is no glass.
	Solid,
	/// Solid texels and holes: leaves, tendrils, grilles.
	Cut,
	/// Half-transparent everywhere: glass.
	Soft,
}

/// The share of a page without any cover, from at most some 16,000 of its texels.
pub(super) fn open(texels: &[[u8; 4]]) -> f32 {
	let (mut n, mut holes) = (0usize, 0usize);
	// An odd step, so that it does not walk down one column of a page.
	for p in texels.iter().step_by((texels.len() / 16384) | 1) {
		n += 1;
		holes += usize::from(p[3] < 8);
	}
	holes as f32 / n.max(1) as f32
}

/// The search for a solid texel ends at the first one.
pub(super) fn cover(texels: &[[u8; 4]]) -> Cover {
	sampled(texels).0
}

pub(super) fn sampled(texels: &[[u8; 4]]) -> (Cover, f32) {
	if texels.iter().any(|p| p[3] > SOLID) {
		let gap = open(texels);
		return if gap > 0.02 { (Cover::Cut, gap) } else { (Cover::Solid, 0.) };
	}
	(if texels.iter().all(|p| p[3] == 0) { Cover::Solid } else { Cover::Soft }, 0.)
}

/// The pages behind an answer, each with its class at that time.
#[derive(Clone, Default)]
pub(super) struct Pages(pub(super) Vec<(u32, Cover)>);

impl Pages {
	pub(super) fn uses(&self, key: u32) -> bool {
		self.0.iter().any(|p| p.0 == key)
	}
	/// The class the answer was given for, when `now` is another one.
	pub(super) fn turned(&self, key: u32, now: Cover) -> Option<Cover> {
		self.0.iter().find(|p| p.0 == key && p.1 != now).map(|p| p.1)
	}
	/// The page that was not there.
	pub(super) fn missing(&self) -> Option<u32> {
		self.0.iter().find(|p| p.1 == Cover::Missing).map(|p| p.0)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn an_answer_falls_only_with_its_class() {
		let page = |alpha: &[u8]| cover(&alpha.iter().map(|&a| [9, 9, 9, a]).collect::<Vec<_>>());
		let (full, cut, soft, empty) = (page(&[255, 255]), page(&[0, 255]), page(&[0, 250]), page(&[0, 0]));
		assert_eq!((full, cut, soft, empty), (Cover::Solid, Cover::Cut, Cover::Soft, Cover::Solid));
		assert_eq!(sampled(&[[0; 4], [255; 4]]), (Cover::Cut, 0.5));
		let mut edge = [[255; 4]; 50];
		edge[0][3] = 7;
		assert_eq!(sampled(&edge), (Cover::Solid, 0.));
		let kept = Pages(vec![(7, full), (8, soft)]);
		// The stand-in was solid, the decoded picture is glass; and the other way round.
		assert_eq!(kept.turned(7, soft), Some(Cover::Solid));
		assert_eq!(kept.turned(8, cut), Some(Cover::Soft));
		// The stand-in was full, the picture has holes: its page has to be marked. A page the body does not use.
		assert_eq!(kept.turned(7, cut), Some(Cover::Solid));
		assert_eq!(kept.turned(8, page(&[1, 90])), None);
		assert_eq!(kept.turned(9, soft), None);
		assert_eq!(kept.missing(), None);
		// A missing page is never an answer.
		let open = Pages(vec![(7, Cover::Missing)]);
		assert_eq!(open.missing(), Some(7));
		assert_eq!(open.turned(7, full), Some(Cover::Missing));
	}
}
