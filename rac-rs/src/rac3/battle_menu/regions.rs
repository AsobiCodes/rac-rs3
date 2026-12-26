//! Where every destination lies in the galaxy of the chart: units of its floor (core 0, 0; rim about 1,250; x right, y towards the
//! viewer), then the height over it. The retail points crowd two corners and repeat, so they only serve a map this table does not know.
//! Made by p85_ui\chart\our own tool: neighbours of the story stay neighbours, no two discs come close to each other from any view.
pub(super) fn place(level: u32, point: (f32, f32)) -> [f32; 3] {
	match level {
		0 => [0., 0., 130.],
		1 => [14., 915., 90.],
		2 => [-815., 527., 24.],
		3 | 6 => [-176., 241., 20.],
		4 => [-507., 675., 35.],
		5 => [777., 45., 20.],
		7 => [950., 458., 104.],
		8 | 27 | 28 => [-863., -529., 250.],
		9 | 29 => [378., 295., 20.],
		10 => [-152., -511., 114.],
		11 => [-451., -112., 71.],
		12 => [134., -334., 97.],
		13 | 23 => [670., -305., 135.],
		14 => [-326., -923., 250.],
		16 | 26 => [443., -541., 43.],
		17 => [-1038., -250., 193.],
		18 => [634., 719., 45.],
		19 => [1014., -346., 262.],
		20 | 22 => [64., -1045., 297.],
		21 => [-498., -444., 163.],
		24 => [592., -878., 288.],
		_ => [(point.0 - 0.5) * 1700., (point.1 - 0.5) * 1700., 330.],
	}
}

#[test]
fn no_two_destinations_touch() {
	let story = [1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18, 19, 20, 21, 24].map(|l| place(l, (0.5, 0.5)));
	for (i, a) in story.iter().enumerate() {
		assert!(a[0].hypot(a[1]) < 1200., "inside the rim");
		for b in &story[..i] {
			assert!((a[0] - b[0]).hypot(a[1] - b[1]) > 300., "regions of their own: {a:?} {b:?}");
		}
	}
	let gap = rac_engine::ui::orbit::galaxy::travel::smallest_gap(&story);
	assert!(gap > 10., "two discs {gap} apart");
}
