//! PAL camera fog. Level 10 keeps the planet resident while a cutscene changes
//! its fog to space. The gameplay file alone still describes the orange sky.
pub type Fog = ([u8; 3], [f32; 4]);

/// PAL: (level, camera basis, fog block). Found by the block's own shape between basis - 0x9000 and basis - 0x6000 in the saves of
/// every map: one block per map, the level file's values in it and other ones where the game changes them. A basis of another
/// overlay (the level before still resident) has no row.
const BLOCKS: [(u32, u32, usize); 32] = [
	(1, 0x1e7800, 0x1df9e4), (2, 0x1e60c0, 0x1de364), (3, 0x1e7280, 0x1df364), (4, 0x1e7600, 0x1df7e4), (5, 0x1e74c0, 0x1df564),
	(6, 0x1e64c0, 0x1de7e4), (7, 0x1e6c80, 0x1dede4), (8, 0x1e6b00, 0x1dec64), (9, 0x1e7940, 0x1dfa64), (10, 0x1e6980, 0x1dece4),
	(11, 0x1e6540, 0x1de7e4), (12, 0x1e7540, 0x1df6e4), (13, 0x1e6f00, 0x1def64), (14, 0x1e6f00, 0x1df0e4), (16, 0x1e7940, 0x1dfae4),
	(17, 0x1e6740, 0x1dea64), (18, 0x1e7880, 0x1dfae4), (19, 0x1e6ec0, 0x1df0e4), (20, 0x1e7c40, 0x1dfbe4), (21, 0x1e64c0, 0x1de764),
	(22, 0x1e78c0, 0x1df764), (23, 0x1e6800, 0x1deae4), (26, 0x1e7600, 0x1df864), (27, 0x1e6440, 0x1de764), (28, 0x1e6300, 0x1de6e4),
	(29, 0x1e7340, 0x1df564), (31, 0x1e7200, 0x1df1e4), (32, 0x1e7a00, 0x1df864), (33, 0x1e7680, 0x1df564), (34, 0x1e7200, 0x1df1e4),
	(35, 0x1e7340, 0x1df2e4), (36, 0x1e75c0, 0x1df564),
];
/// Maps whose live fog also counts in play (approved so); on the others only a `film` asks for it.
const IN_PLAY: [u32; 4] = [10, 12, 18, 19];

pub fn read(ram: &[u8], level: u32, basis: u32, film: bool) -> Option<Fog> {
	if level == 0 || !(film || IN_PLAY.contains(&level)) {
		return None;
	}
	let address = BLOCKS.iter().find(|b| (b.0, b.1) == (level, basis))?.2;
	decode(ram.get(address..address + 20)?)
}

/// A film the game shows without the wide bars (the flight after Veldin's landing): the game steers the camera itself and it stands
/// far from the hero. A fall is no film: there the camera stays above him, so only the way across counts. While he sits in something
/// (state 0x31: ship, turret, vehicle) the camera flags still say "follows" though a film runs; no camera that follows him is so far away
/// [C: log of save 0003, fields 1020 to 1140, flags 1, 28 to 62 m]. `was` = the field before was one: a shot that comes nearer stays one.
pub fn far_view(ram: &[u8], field: u64, eye: [f32; 3], was: bool) -> bool {
	if rac_engine::devtune::f32("film_far", 1.) <= 0.5 { return false; }
	let word = |a| crate::addrs::u32_at(ram, a);
	let (Some(x), Some(y)) = (word(0x1a4c60).map(f32::from_bits), word(0x1a4c64).map(f32::from_bits)) else { return false };
	let across = (x - eye[0]).hypot(y - eye[1]);
	let steered = word(0x1a71a4) == Some(0x31) || !crate::camera_mode::follow(ram);
	let far = steered && (if was { 22.0 } else { 25.0 }..400.0).contains(&across);
	if field % 30 == 0 && std::env::var_os("RAC_FOG_LOG").is_some() {
		eprintln!("rac3: far view {far}: field {field} across {across:.1} state {:x?} flags {:x?}", word(0x1a71a4), word(0x1a6200));
	}
	far
}

fn decode(data: &[u8]) -> Option<Fog> {
	let word = |i| f32::from_le_bytes(data[i..i + 4].try_into().unwrap());
	let (near, far, high, low) = (word(4) / 1024., word(8) / 1024., word(12), word(16));
	if data[3] != 0 || !(0. <= near && near < far && far <= 65536. && high == 255. && (0.0..=high).contains(&low)) {
		return None;
	}
	Some(([data[0], data[1], data[2]], [near, far, high, low]))
}

#[test]
fn station_and_surface_keep_separate_fog() {
	let mut ram = vec![0; 0x1decf8];
	for (rgb, near, far, low) in [([1, 1, 1], 256., 512., 249.), ([200, 100, 0], 30., 100., 127.)] {
		ram[0x1dece4..0x1dece7].copy_from_slice(&rgb);
		for (dst, v) in ram[0x1dece8..].chunks_exact_mut(4).zip([near * 1024.0f32, far * 1024., 255., low]) {
			dst.copy_from_slice(&v.to_le_bytes());
		}
		assert_eq!(read(&ram, 10, 0x1e6980, false), Some((rgb, [near, far, 255., low])));
		assert_eq!(read(&ram, 10, 0x1e6984, false), None);
		assert_eq!(read(&ram, 19, 0x1e6980, true), None);
	}
	ram[0x1decec..0x1decf0].copy_from_slice(&f32::NAN.to_le_bytes());
	assert_eq!(read(&ram, 10, 0x1e6980, false), None);
	assert_eq!(read(&[], 10, 0x1e6980, false), None);
}
