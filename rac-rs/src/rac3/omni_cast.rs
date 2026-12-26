//! Same terrain and two-sided collision mask as the native camera.
use crate::addrs::{u32_at, CUR_LEVEL};
use std::sync::Mutex;

pub fn cast(c: &mut ee_oracle::cpu::Cpu, a: [f32; 3], b: [f32; 3]) -> Option<Option<[f32; 6]>> {
	static BUDGET: Mutex<(u64, u32)> = Mutex::new((0, 0));
	let tick = rac_engine::omni::tick_no();
	{
		let mut budget = BUDGET.lock().ok()?;
		if budget.0 != tick {
			*budget = (tick, 0)
		}
		if budget.1 >= 64 {
			return None;
		}
		budget.1 += 1;
	}
	if !valid(a, b) {
		return None;
	}
	let ram = &c.mem.ram;
	if crate::omni_bind::mode(ram) != Some(crate::omni_bind::MODE_PLAY) {
		return None;
	}
	let world = crate::cam3_hand::terrain_for(u32_at(ram, CUR_LEVEL)? as usize)?;
	Some(
		world
			.line(a, b, rac_formats::physics::qmask::TWO_SIDED)
			.map(|h| [h.p[0], h.p[1], h.p[2], 0., 0., 0.]),
	)
}

fn valid(a: [f32; 3], b: [f32; 3]) -> bool {
	let d = a.into_iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>();
	(1e-8..=160000.).contains(&d) && a.iter().chain(&b).all(|x| x.abs() < 65536.)
}

#[test]
fn segment_limits() {
	assert!(valid([0.; 3], [400., 0., 0.]));
	for p in [[0.; 3], [401., 0., 0.], [f32::NAN; 3], [f32::INFINITY; 3]] {
		assert!(!valid([0.; 3], p))
	}
}
