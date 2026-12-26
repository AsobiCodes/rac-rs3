use super::{Job, State, take};
use super::super::Live;

// Model Mem::vif1_kick with phase-2 tags and phase-0 payloads, including NEXT.
fn packet(test: bool, cbp: u32, depth: u32) -> Job {
	let mut words = Vec::new();
	let mut marks = vec![(0, 0)];
	let mut push = |data: &[u32]| {
		marks.push((words.len(), 2));
		words.extend([0, if data.is_empty() { 0 } else { 0x50000000 | (data.len() / 4) as u32 }]);
		marks.push((words.len(), 0));
		words.extend_from_slice(data);
	};
	let tbp = cbp + 4;
	for (base, side, q, data) in [(0x10000 | cbp, 16, 64, 0x80808080), (0x13010000 | tbp, 64, 256, 0)] {
		push(&[3,0x10000000,14,0,0,base,0x50,0,side,side,0x52,0,0,0,0x53,0,0x8000|q,0x08000000,0,0]);
		push(&vec![data; 4 * q as usize]);
	}
	push(&[0x8001,0x20000000,0xee,0,1,0,0x3f,0,0x11304000,0x80000005,6,0]);
	push(&[]);
	if test {
		push(&[0x8001,0x30000000,0xeee,0,0x5380b,0,0x47,0,0x44,0,0x42,0,0x120,0xff90,0x14,0]);
	}
	push(&[0x8001,0x10000000,14,0,0x44,0x80,0x42,0]);
	push(&[
		0x8001,0xb4000000,0x35353106,0x535,0x99304000|tbp,0x80000005|(cbp<<5),0x154,0,0x4000fe0f,0,
		0x100010,0,0x80e881b0,depth,0x1003f0,0,0x7f0781b0,depth,
		0x3f00010,0,0x80e87e3f,depth,0x3f003f0,0,0x7f077e3f,depth,0,0,
	]);
	Job::Vif1(words, marks, 0)
}

fn stream(job: &Job) -> &[u32] {
	let Job::Vif1(w, _, _) = job else { unreachable!() };
	w
}

#[test]
fn native_strip_is_sharp_and_centred_without_a_duplicate() {
	for (test, cbp) in [(true, 0x3359), (false, 0x3149), (false, 0x32c8)] {
		let mut jobs = [packet(test, cbp, 0xfffff3)];
		let mut expected = stream(&jobs[0]).to_vec();
		let strip = expected.len() - 28;
		expected[strip + 2..strip + 4].copy_from_slice(&[0x3d3d3106,0xd3d]);
		let mut state = State::default();
		let icon = take(&mut jobs, &mut state, false).unwrap();
		assert_eq!(icon.texture.rgba[0], [128,128,128,255]);
		assert_eq!(icon.colour, [15./128., 254./128., 0., 0.5]);
		let c = icon.corners;
		assert!(c[0][1] > c[1][1] && c[0][0] > c[3][0]);
		for k in 0..2 { assert!((c[0][k] + c[2][k] - 1.).abs() < 1e-6); }
		assert_eq!(stream(&jobs[0]), expected.as_slice());
		assert!(take(&mut jobs, &mut state, false).is_none());
	}
}

#[test]
fn ps2_world_and_unknown_texture_are_untouched() {
	for (native, z, missing) in [(false,0xfffff3,false), (true,5200,false), (true,0xfffff3,true)] {
		let live = Live::default();
		let mut jobs = [packet(true, 0x3359, z)];
		let Job::Vif1(w, _, _) = &mut jobs[0] else { unreachable!() };
		if missing { w[7] += 1; }
		let original = w.clone();
		live.route(1, &mut jobs, native);
		assert_eq!(stream(&jobs[0]), original.as_slice());
		assert!(live.at(1).is_none());
	}
}

#[test]
fn translated_sights_stay_off_centre() {
	let mut jobs = [packet(false, 0x3149, 0xfffff3)];
	let Job::Vif1(words, marks, _) = &mut jobs[0] else { unreachable!() };
	let strip = marks.last().unwrap().0;
	for i in [12,16,20,24] { words[strip + i] += 0x400; }
	let c = take(&mut jobs, &mut State::default(), false).unwrap().corners;
	assert!(((c[0][0] + c[2][0]) * 0.5 - 0.625).abs() < 0.0001);
}

#[test]
fn explicit_test_preserves_a_different_uv_rectangle() {
	let mut jobs = [packet(true, 0x3359, 0xfffff3)];
	let Job::Vif1(words, marks, _) = &mut jobs[0] else { unreachable!() };
	let strip = marks.last().unwrap().0;
	for i in [10, 18] { words[strip + i] += 16; }
	let icon = take(&mut jobs, &mut State::default(), false).unwrap();
	assert_eq!(icon.uv, [2. / 64., 1. / 64., 63. / 64., 63. / 64.]);
}

#[test]
fn rejected_or_split_packets_never_borrow_old_art() {
	let mut state = State::default();
	assert!(take(&mut [packet(true, 0x3359, 0xfffff3)], &mut state, false).is_some());
	for change in 0..9 {
		let mut job = packet(change != 3, 0x3359, 0xfffff3);
		let Job::Vif1(w, m, _) = &mut job else { unreachable!() };
		let strip = m.last().unwrap().0;
		match change {
			0 => w[strip + 21] = 0xfffff0, // a single different Z vertex
			1 => w[strip + 10] = 0, // other UV layout
			2 => w[strip - 1] = 0x50000008, // wrong transfer length
			3 => w[strip - 6] = 0x48, // other blend
			4 => w[m[14].0 + 4] = 0x5000b, // other explicit TEST
			5 => m[6].1 = 2, // image header outside a data block
			6 => w[m[6].0 + 5] ^= 0x10000, // different destination stride
			7 => { w.pop(); } // truncated strip
			_ => { m.drain(..9); } // no upload marks in this job
		}
		let expected = w.clone();
		assert!(take(std::slice::from_mut(&mut job), &mut state, false).is_none(), "case {change}");
		assert_eq!(stream(&job), expected.as_slice());
	}
}

#[test]
fn sibling_hud_strips_pass_through_on_both_sides() {
	let mut jobs = [packet(false, 0x3149, 0xfffff0), packet(false, 0x3149, 0xfffff3), packet(true, 0x3149, 0xfffff0)];
	let before = [stream(&jobs[0]).to_vec(), stream(&jobs[2]).to_vec()];
	assert!(take(&mut jobs, &mut State::default(), false).is_some());
	assert_eq!(stream(&jobs[0]), before[0].as_slice());
	assert_eq!(stream(&jobs[2]), before[1].as_slice());
}

#[test]
fn fields_can_alternate_state_layouts_without_blinking_or_sticking() {
	let live = Live::default();
	let visible = || live.at(1).is_some();
	for explicit in [true, false, false, true, false] {
		live.route(1, &mut [packet(explicit, 0x3149, 0xfffff3)], true);
		assert!(visible());
		live.route(1, &mut [], true);
		assert!(visible());
	}
	live.route(1, &mut [packet(false, 0x3149, 0xfffff0)], true);
	assert!(!visible());
	live.route(1, &mut [packet(false, 0x3149, 0xfffff3)], true);
	assert!(visible());
	live.route(1, &mut [], false);
	assert!(!visible());
}

#[test]
fn the_sight_follows_the_presented_field_across_a_queued_release() {
	let live = Live::default();
	let mut view = crate::aim_hud::Display::default();
	live.route(100, &mut [packet(true, 0x3149, 0xfffff3)], true);
	live.route(101, &mut [packet(false, 0x3149, 0xfffff0)], true);
	live.route(102, &mut [packet(false, 0x3149, 0xfffff3)], true);
	view.receive(&live, 100);
	assert!(view.icon.is_some());
	assert!(live.at(101).is_none());
	assert!(live.at(102).is_some());
	live.route(116, &mut [packet(false, 0x3149, 0xfffff0)], true);
	assert!(live.at(100).is_none());
	assert!(view.icon.is_some(), "redraws keep the presented frame");
	view.receive(&live, 101);
	assert!(view.icon.is_none());
	live.route(118, &mut [packet(false, 0x3149, 0xfffff3)], true);
	assert!(live.at(102).is_none(), "wrapped entry must match its field");
	view.receive(&live, 118);
	assert!(view.icon.is_some());
}
