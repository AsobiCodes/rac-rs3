//! Find-out runs: RAC3_TRAVEL="FIELD:LEVEL;FIELD:LEVEL" asks the running level's code for another level, as the ship does.
//!
//! How retail travels [C: static read of every level's code, notes our notes "level travel"]: the level main loop
//! (level 1: 0x3f0c38..0x3f1118) runs until the EXIT FLAG 0x1d6674 (gp - 0x623c, gp = 0x1dc8b0; elsewhere on five levels, addrs.rs `exit_flag_at`) is set;
//! after it the code reads the TARGET LEVEL word and calls the loader. The target word moves per level (level 1 0x1dfb44, level 2
//! 0x1de4c4, ...).
//! Writing the target and then the flag is the same request [I: not the path through the transition manager 0x435ce8].

/// `sw v0,-0x623c(gp)`: the write of the exit flag. [b159 P11c-1] -0x61ec on levels 12, 18, 26, 29 and -0x61fc on level 19.
const SW_FLAG: u32 = 0xaf82_9dc4;
const SW_FLAGS: [u32; 3] = [SW_FLAG, 0xaf82_9e14, 0xaf82_9e04];
/// `lui at,0x1e`.
const LUI_AT: u32 = 0x3c01_001e;

fn rd(ram: &[u8], a: usize) -> u32 {
	ram.get(a..a + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The target level word of the loaded level's travel request, found by the code shape above.
pub(crate) fn find(ram: &[u8]) -> Option<u32> {
	let end = ram.len().min(0x60_0000);
	(0x30_000c..end.saturating_sub(4)).step_by(4).find_map(|p| {
		let w = |back: usize| rd(ram, p - back);
		let sw = w(8);
		let ok = SW_FLAGS.contains(&rd(ram, p)) && w(4) >> 26 == 4 && sw >> 26 == 0x2b && sw >> 21 & 31 == 1 && w(12) == LUI_AT;
		ok.then(|| 0x1e_0000u32.wrapping_add((sw & 0xffff) as u16 as i16 as i32 as u32))
	})
}

/// The requests of RAC3_TRAVEL, soonest first.
#[derive(Default)]
pub(crate) struct Travel {
	list: Vec<(u64, u32)>,
}

impl Travel {
	pub(crate) fn from_env() -> Travel {
		Travel { list: std::env::var("RAC3_TRAVEL").map(|s| parse(&s)).unwrap_or_default() }
	}

	/// After field `field`: a request that is due is written into the game's RAM (target first, then the flag).
	pub(crate) fn field(&mut self, m: &mut ee_oracle::Machine, field: u64) {
		let Some(i) = self.list.iter().position(|r| r.0 == field) else { return };
		let (_, level) = self.list.remove(i);
		match find(&m.cpu.mem.ram) {
			Some(target) => {
				m.cpu.mem.wr32(target, level);
				let flag = crate::addrs::exit_flag_at(&m.cpu.mem.ram); // [b159 P11c-1]
				m.cpu.mem.wr32(flag, 1);
				eprintln!("rac3-play: travel at field {field}: level {level} (target word {target:#x})");
			}
			None => eprintln!("rac3-play: travel at field {field}: no travel request code in this level"),
		}
	}
}

fn parse(s: &str) -> Vec<(u64, u32)> {
	s.split(';').filter_map(|p| p.trim().split_once(':')).filter_map(|(f, l)| Some((f.trim().parse().ok()?, l.trim().parse().ok()?))).collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn finds_the_target_word_by_the_code_shape() {
		let mut ram = vec![0u8; 0x40_0000];
		for (i, c) in [LUI_AT, 0xac24_fb44u32, 0x1000_0004, SW_FLAG].iter().enumerate() {
			ram[0x34_0000 + 4 * i..][..4].copy_from_slice(&c.to_le_bytes());
		}
		assert_eq!(find(&ram), Some(0x1d_fb44));
		assert_eq!(find(&vec![0u8; 0x40_0000]), None);
	}

	#[test]
	fn parses_the_request_list() {
		assert_eq!(parse("3000:2; 5000:5"), [(3000, 2), (5000, 5)]);
		assert!(parse("x").is_empty());
	}
}
