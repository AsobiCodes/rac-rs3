//! Local-only regressions for B40 fields and B49 player saves. The .q files are
//! *after* VIF dispatch, so they cannot supply the marks that Live::route
//! sees. Recover the actual tag stream from the matching RAM snapshot and
//! check every payload byte against the independent GS recording where available.
use super::{Icon, Job, Live};
use std::path::Path;
use std::sync::Arc;

fn capture(dir: &Path, file: &str, len: u64) -> Vec<u8> {
	let path = dir.join(file);
	let f = std::fs::metadata(&path).unwrap_or_else(|e| panic!("required capture {}: {e}", path.display()));
	assert_eq!(f.len(), len, "wrong or truncated {file}");
	std::fs::read(path).unwrap()
}

fn words(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
	bytes.chunks_exact(4).map(|w| u32::from_le_bytes(w.try_into().unwrap()))
}

fn fingerprint(bytes: impl Iterator<Item = u8>) -> u64 {
	bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

// One contiguous draw, including its palette, pixels, flush and state.
// Same TTE phase-2 tag and phase-0 data marks as Mem::vif1_kick, including
// the zero-length NEXT. The shorter chain inherits TEST.
fn recorded_job(ram: &[u8], mut tag: usize, gif: Option<&[u8]>) -> Job {
	let mut stream = Vec::new();
	let mut marks = vec![(0, 0)];
	let mut at = 0;
	let tags: &[u32] = if gif.is_some() { &[1, 3, 1, 3, 3, 2, 3, 1, 1] } else { &[1, 3, 1, 3, 3, 2, 1, 1] };
	for &expected in tags {
		let mut header = words(&ram[tag..tag + 16]);
		let t = header.next().unwrap();
		let addr = header.next().unwrap() as usize;
		assert_eq!(t >> 28, expected);
		let size = (t & 0xffff) as usize * 16;
		let inline = tag + 16;
		let (start, next) = match expected {
			1 => (inline, inline + size),
			2 => (inline, addr),
			3 => (addr, inline),
			_ => unreachable!(),
		};
		let recorded = &ram[start..start + size];
		if let Some(gif) = gif {
			assert!(gif[at..at + size] == *recorded, "RAM and GIF disagree at tag {tag:#x}");
		}
		marks.push((stream.len(), 2));
		stream.extend(header);
		marks.push((stream.len(), 0));
		stream.extend(words(recorded));
		at += size;
		tag = next;
	}
	assert_eq!(at, gif.map_or(5472, |data| data.len()));
	Job::Vif1(stream, marks, 0)
}

fn job(ram: &[u8], tag: usize, gif: &[u8]) -> Job {
	recorded_job(ram, tag, Some(gif))
}

// Count all strips with this register list in the full dispatched field,
// independently of the preselected DMA spans used for byte comparisons.
fn field_strips(gif: &[u8], expected_at: usize, other: usize) {
	let mut sights = Vec::new();
	let mut siblings = 0;
	for at in (0..=gif.len() - 112).step_by(16) {
		if gif[at+8..at+12] != 0x35353106u32.to_le_bytes() { continue; }
		let strip: Vec<_> = words(&gif[at..at + 112]).collect();
		assert_eq!(&strip[..4], &[0x8001, 0xb4000000, 0x35353106, 0x535]);
		match [strip[13], strip[17], strip[21], strip[25]] {
			[0xfffff3, 0xfffff3, 0xfffff3, 0xfffff3] => sights.push(at),
			[0xfffff0, 0xfffff0, 0xfffff0, 0xfffff0] => siblings += 1,
			_ => panic!("unexpected depth at {at:#x}"),
		}
	}
	assert_eq!(sights, [expected_at]);
	assert_eq!(siblings, other);
}

fn route(live: &Live, mut job: Job, tint: u32, hash: u64, extent: [f32; 2]) -> Icon {
	let Job::Vif1(w, marks, _) = &job else { unreachable!() };
	let mut expected = w.clone();
	let strip = marks.last().unwrap().0;
	assert_eq!(w[strip + 8], tint);
	assert_eq!(w[strip + 2..strip + 4], [0x3535_3106, 0x535]);
	expected[strip + 2..strip + 4].copy_from_slice(&[0x3d3d_3106, 0xd3d]);
	live.route(1, std::slice::from_mut(&mut job), true);
	let Job::Vif1(actual, _, _) = job else { unreachable!() };
	assert!(actual == expected, "only the captured strip's two register-list words may change");
	let icon = live.at(1).expect("real draw did not route to the native sight");
	assert_eq!((icon.texture.w, icon.texture.h, icon.texture.rgba.len()), (64, 64, 4096));
	assert_eq!(fingerprint(icon.texture.rgba.iter().flatten().copied()), hash);
	assert_eq!(icon.colour, tint.to_le_bytes().map(|b| b as f32 / 128.));
	assert_eq!(icon.uv, [1. / 64., 1. / 64., 63. / 64., 63. / 64.]);
	let upload = icon.mask_for_upload().unwrap();
	let edge = |tex: &[[u8; 4]]| -> f64 {
		(0..tex.len() - 64).map(|i| {
			let delta = |j: usize| (f64::from(tex[i][3]) - f64::from(tex[j][3])).powi(2);
			delta(i + 64) + if i % 64 < 63 { delta(i + 1) } else { 0. }
		}).sum()
	};
	let gain = edge(&upload.rgba) / edge(&icon.texture.rgba);
	let ink = |tex: &[[u8; 4]]| tex.iter().map(|p| f64::from(p[3])).sum::<f64>();
	let coverage = ink(&upload.rgba) / ink(&icon.texture.rgba);
	eprintln!("sight {hash:x} edge energy {gain:.3} coverage {coverage:.3}");
	assert!(gain > 1.05 && (0.9..=1.1).contains(&coverage));
	for (a, b) in icon.texture.rgba.iter().zip(upload.rgba.iter()) {
		assert_eq!(a[..3], b[..3]);
		if a[3] == 0 { assert_eq!(b[3], 0); }
	}

	// Independently measured half-extents in 12.4 units. Strips differ
	// by a quarter turn, and both must keep their centre at (0.5, 0.5).
	let [x, y] = extent;
	let expected = if x < 0. { [[x,y], [-x,y], [-x,-y], [x,-y]] }
		else { [[x,y], [x,-y], [-x,-y], [-x,y]] };
	for ([u, v], [dx, dy]) in icon.corners.into_iter().zip(expected) {
		assert!(((u - 0.5) * 8192. - dx).abs() < 0.001);
		assert!(((v - 0.5) * 7168. - dy).abs() < 0.001);
	}
	icon
}

#[test]
#[ignore = "requires B40 bay39/sw39 .ram and .q, plus icon39.q in RAC3_AIM_CAPTURES"]
fn b40_recorded_aim() {
	let path = std::env::var_os("RAC3_AIM_CAPTURES").expect("set RAC3_AIM_CAPTURES to the B40 capture directory");
	let dir = Path::new(&path);
	let live = Live::default();
	let bay = capture(dir, "bay39.q", 3_445_040);
	field_strips(&bay, 0x330cc0, 0);
	let gif = &bay[0x330cc0 - 0x1530..0x330cc0 + 112];
	let bay_job = job(&capture(dir, "bay39.ram", 1 << 25), 0x703360, gif);
	let a = route(&live, bay_job, 0x408c_fe93, 0x0f27_84fb_e255_1969, [440.5, 240.5]);

	let sw = capture(dir, "sw39.q", 2_048_480);
	field_strips(&sw, 0x1dde20, 8);
	let gif = &sw[0x1dde20 - 0x1530..0x1dde20 + 112];
	let ram = capture(dir, "sw39.ram", 1 << 25);
	let sw_job = job(&ram, 0x70ff70, gif);
	let b = route(&live, sw_job, 0x4000_fe0f, 0xc9bc_2975_cd53_5ab6, [-240.5, 240.5]);
	assert!(!Arc::ptr_eq(&a.texture, &b.texture));

	// icon39 has no RAM dump. Compare its entire recorded payload to sw39
	// except RGBAQ, then replay its actual animated tint with the same tags.
	let icon = capture(dir, "icon39.q", 2_864_080);
	field_strips(&icon, 0x2a5010, 8);
	let retint = &icon[0x2a5010 - 0x1530..0x2a5010 + 112];
	assert!(gif[..0x1550] == retint[..0x1550] && gif[0x1554..] == retint[0x1554..]);
	let mut next = job(&ram, 0x70ff70, gif);
	let Job::Vif1(w, marks, _) = &mut next else { unreachable!() };
	w[marks.last().unwrap().0 + 8] = words(&retint[0x1550..]).next().unwrap();
	let c = route(&live, next, 0x4034_fe40, 0xc9bc_2975_cd53_5ab6, [-240.5, 240.5]);
	assert!(Arc::ptr_eq(&b.texture, &c.texture));
	assert_ne!(b.colour, c.colour);

	let mut original = job(&ram, 0x70ff70, gif);
	let Job::Vif1(w, _, _) = &original else { unreachable!() };
	let before = w.clone();
	live.route(1, std::slice::from_mut(&mut original), false);
	let Job::Vif1(w, _, _) = original else { unreachable!() };
	assert!(w == before, "F1 picture must keep all draw commands");
	assert!(live.at(1).is_none());
}

// The save is a RAM snapshot, not an ordered field. Follow the specific
// connected tags only. Other copies in old DMA buffers are not live draws.
fn player_job(path: &Path, file: &str, size: u64, field: u64, tag: usize) -> Job {
	let save = crate::states::unpack(&capture(path, file, size)).expect("invalid player save");
	assert_eq!(save.field, field);
	let (_, ram) = save.files.iter().find(|(name, _)| name == "eeMemory.bin").unwrap();
	assert_eq!(ram.len(), 1 << 25);
	recorded_job(ram, tag, None)
}

#[test]
#[ignore = "requires B49 quick_0020, quick_0021 and quick_0023 .r3s in RAC3_AIM_PLAYER"]
fn b49_recorded_aim() {
	let path = std::env::var_os("RAC3_AIM_PLAYER").expect("set RAC3_AIM_PLAYER to the B49 capture directory");
	let dir = Path::new(&path);
	let live = Live::default();
	let square = player_job(dir, "quick_0020.r3s", 42_518_369, 11468, 0x71a180);
	let a = route(&live, square, 0x40bffec2, 0xc9bc_2975_cd53_5ab6, [-240.5, 240.5]);
	let green = player_job(dir, "quick_0021.r3s", 42_518_333, 11768, 0x7146f0);
	let b = route(&live, green, 0x4002fe11, 0xc9bc_2975_cd53_5ab6, [-240.5, 240.5]);
	assert!(Arc::ptr_eq(&a.texture, &b.texture));
	assert_ne!(a.colour, b.colour);
	let wide = player_job(dir, "quick_0023.r3s", 42_524_280, 21377, 0x740850);
	let c = route(&live, wide, 0x40c4fec8, 0x0f27_84fb_e255_1969, [440.5, 240.5]);
	assert!(!Arc::ptr_eq(&b.texture, &c.texture));
}
