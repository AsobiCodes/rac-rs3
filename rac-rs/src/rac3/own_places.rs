//! Where the disc's own scenery stands instead of the new bodies (`Looks::original_shape`): there the new shape closes or narrows a way the
//! game leaves open. World boxes of one map, low corner and high corner; an empty list = the whole map. A single piece of the disc is named by
//! its middle (`at`; `--solid-scan` writes them into `mN_C.who`).
type V3 = [f32; 3];
type Box3 = [V3; 2];
/// A piece of the disc by the middle of its box: small, so that no block beside it changes too.
const fn at(x: f32, y: f32, z: f32) -> Box3 { [[x - 0.06, y - 0.06, z - 0.06], [x + 0.06, y + 0.06, z + 0.06]] }

/// A big piece, alone far and wide: as `at` with more room for its middle.
const fn big(x: f32, y: f32, z: f32) -> Box3 { [[x - 0.5, y - 0.5, z - 0.5], [x + 0.5, y + 0.5, z + 0.5]] }
/// The Starship Phoenix from outside, seen in the film before the landing [C: save 0031, disc ties 666 hull, 669 wings, 672 rear, 673 turrets;
/// the same places on maps 3 and 6]: our body is dented and its engines are closed. The 138 small lamps (667) stay ours.
const PHOENIX: [Box3; 7] = [big(125.828, 362.823, 338.607), big(238.278, 277.666, 332.986), big(13.378, 277.666, 332.986), big(125.828, 219.122, 390.818),
	big(125.828, 341.25, 373.92), big(125.828, 390.119, 373.624), big(125.828, 438.218, 371.86)];
/// The tube the player runs through on map 21, whole [C: saves 0113 to 0118, disc ties 7365 straight, 7366 bend, 7369 ring, 7367 mouth]: of its 5.1 m
/// our bodies leave 1.7 m, the same fault as in the sewers of map 28.
const TUBE_21: [Box3; 27] = [
	at(143.25, 514., 900.), at(147.75, 514., 900.), at(159., 476., 900.), at(159., 502., 900.), at(171., 464., 900.),
	at(217., 464., 900.), at(285., 464., 900.), at(291., 464., 900.), at(314., 464., 832.), at(314., 464., 878.),
	at(326., 464., 820.), at(374., 464., 820.), at(428., 464., 820.), at(156.499, 511.499, 900.), at(161.501, 466.501, 900.),
	at(316.501, 464., 822.501), at(430.954, 464., 820.), at(174., 464., 900.), at(214., 464., 900.), at(222., 464., 900.),
	at(280., 464., 900.), at(294., 464., 900.), at(314., 464., 835.), at(314., 464., 875.), at(314., 464., 881.),
	at(377., 464., 820.), at(425., 464., 820.),
];

/// Pieces whose new body leaves the disc's shape too far (floor too high, a part missing, a rim several times too wide): measured on all maps by
/// `--shape-scan`, "map x y z" a line. RAC_TUNE shape_rule=0 = only the places written above.
fn rule(level: usize) -> Option<&'static [Box3]> {
	static LIST: std::sync::OnceLock<Lists> = std::sync::OnceLock::new();
	if rac_engine::devtune::f32("shape_rule", 1.) < 0.5 { return None; }
	LIST.get_or_init(|| {
		let mut m = read(include_str!("own_rule.txt"));
		for (map, more) in [(3, &PHOENIX[..]), (6, &PHOENIX[..]), (21, &TUBE_21[..])] { if let Some(l) = m.get_mut(&map) { l.extend(more); } }
		m
	}).get(&level).map(Vec::as_slice)
}
type Lists = std::collections::HashMap<usize, Vec<Box3>>;
fn read(text: &str) -> Lists {
	let mut m = Lists::new();
	for l in text.lines().filter(|l| !l.starts_with('#')) {
		let v: Vec<f32> = l.split_whitespace().take(4).filter_map(|x| x.parse().ok()).collect();
		if let [map, x, y, z] = v[..] { m.entry(map as usize).or_default().push(at(x, y, z)); }
	}
	m
}
/// Trial list "map x y z" a line, for looks without a new exe (`RAC_OWN_PLACES`): with it the built in list of these maps does not count.
fn trial(level: usize) -> Option<&'static [Box3]> {
	static LIST: std::sync::OnceLock<Lists> = std::sync::OnceLock::new();
	LIST.get_or_init(|| read(&std::env::var_os("RAC_OWN_PLACES").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default())).get(&level).map(Vec::as_slice)
}
/// RAC_TUNE film_hull = the ship of maps 3 and 6 alone, on by default, original_shape = the other places and the trial list, on too; both 0 = the new bodies everywhere.
pub fn boxes(level: usize) -> Option<&'static [Box3]> {
	let all = rac_engine::devtune::f32("original_shape", 1.) > 0.5;
	if let Some(t) = trial(level).filter(|_| all) { return Some(t); }
	if let Some(l) = rule(level).filter(|_| all && level != 28) { return Some(l); }
	if matches!(level, 3 | 6) { return (rac_engine::devtune::f32("film_hull", 1.) > 0.5).then_some(&PHOENIX[..]); }
	if !all { return None; }
	match level {
		// The sewers of Aquatos: our tubes are narrower than the game's, hide the side ways and lie over the slime [C: save 0080, walls on 31834 m2 of floor].
		28 => Some(&[]),
		21 => Some(&TUBE_21),
		_ => None,
	}
}
/// The sewers' tubes and rings carry the tie shine (ALPHA 0x58, a reflection picture times the picture's own alpha, [C] classes 6927 to 6929 and
/// 7119, layer picture 4): full on the ring (alpha 0x80), a fifth to a third on the walls. It turns the red brown ring (88,68,66) into the grey
/// of the PS2 (92,113,115 left, 134,125,119 right, save 0080). Factors of the ring from three pictures of ours (without, with 1.15 2.2 3.0, PS2): there
/// our light is red and part of the colour is gloss, which no factor reaches. RAC_TUNE tube_shine, read when the map loads.
pub fn tone(level: usize) -> &'static [(u32, [f32; 3])] {
	if level != 28 || rac_engine::devtune::f32("tube_shine", 1.) < 0.5 { return &[]; }
	&[(0x20018, [1.6, 4.1, 5.2]), (0x20019, [1.6, 4.1, 5.2]), (0x2001a, [2.2, 3.8, 3.2]),
		(0x20000, [1.35; 3]), (0x20001, [1.15; 3]), (0x20002, [1.3; 3]), (0x20003, [1.3; 3])]
}
/// The bolts on the seams of the sewers' tubes and the clamps at their rings (plant table [C]: dark pictures 0x30001, 0x30018, 0x3001c under the colour
/// of the instance, 35,81,80 and 156,238,243 at save 0080, red or orange in other tubes): our bodies know only the pink brown picture. RAC_TUNE
/// tube_bolts, read when the map loads.
pub fn tint(level: usize) -> &'static [u32] {
	if level != 28 || rac_engine::devtune::f32("tube_bolts", 1.) < 0.5 { return &[]; }
	&[3719, 3721, 3723, 3725, 3730, 3731, 3732, 3734, 3736, 3739, 3741, 3743, 3744, 3748]
}
/// The lounge of the Starship Phoenix behind the bars (maps 3 and 6: aquarium, sofas, round table; saves 0036, 0155, 0156): the disc lights it nearly
/// white (light pair 0 = 0.82 0.83 0.88), our lamps there were 0.55 0.84 0.59.
pub fn room_hue(level: usize) -> &'static [rac_engine::viewer::room_hue::Room] {
	use rac_engine::viewer::room_hue::Room;
	const LOUNGE: [Room; 1] = [Room { low: [40., 143., 105.], high: [103., 205., 135.], light: [0.9, 1., 1.2], share: 0.8, gain: 1.35 }];
	if matches!(level, 3 | 6) { &LOUNGE } else { &[] }
}
