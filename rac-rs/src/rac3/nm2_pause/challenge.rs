//! End Challenge opens a modal inside the root, without pushing a new page.
//! The live flag is a GP-relative byte read by the root input preflight.
//! Marcadia q8: h = 0x48f360, preflight = 0x48eab8, flag = W - 0x20.
//! Decode the relocated code, never the level number or a fixed data address.

use super::{imm, jal_target, Act, Ask, Root};
use crate::pause_root::{rd, CROSS, TRIANGLE};
use ee_oracle::cpu::Cpu;
use rac_engine::ui::UiSound;

fn target(ram: &[u8], at: u32) -> Option<u32> {
	let op = rd(ram, at)?;
	(op >> 26 == 3).then(|| jal_target(op, at))
}

// Match the check of the state byte, question text id and write of state 2.
// The root and dialog share GP. Field-side code knows W, not the live register.
fn dialog(ram: &[u8], h: u32, gp: u32) -> Option<u32> {
	let pre = target(ram, h + 0x28)?;
	let flag = rd(ram, pre + 0xc)?;
	if flag >> 16 != 0x9390 || rd(ram, pre + 0x58)? != 0x2404_1031
		|| rd(ram, pre + 0x80)? != (0xa383_0000 | (flag & 0xffff)) {
		return None;
	}
	let phase = *ram.get(gp.wrapping_add(imm(flag)) as usize)?;
	(phase == 2).then_some(pre)
}

pub fn up(ram: &[u8], h: u32, widget: u32) -> bool {
	rd(ram, h + 0x54).is_some_and(|load| {
		load >> 16 == 0x8f88 && dialog(ram, h, widget.wrapping_sub(imm(load))).is_some()
	})
}

impl Root {
	/// The real Cross / Triangle reach the original dialog handler for as long
	/// as the player holds them. A mouse click targets a particular answer.
	pub fn question(&mut self, buttons: &mut u16, ask: Option<Ask>) -> Option<Act> {
		let press = *buttons;
		*buttons &= CROSS | TRIANGLE;
		super::hold_eat(press & !*buttons);
		self.up = false; // re-adopt the root cursor and held bits on cancellation
		let edge = *buttons & !self.prev;
		self.prev = *buttons;
		if let Some(Ask::Answer(yes)) = ask {
			*buttons = 0;
			return Some(Act::Answer(yes));
		}
		if edge != 0 {
			crate::nm1_hush::tick(UiSound::Select);
		}
		None
	}
}

// The box's input routine stores done=1 and result=1 (Yes) or 2 (No).
// Check both branches and the still-open box before accepting a mouse answer.
// The original preflight handles the result and all challenge transitions.
fn words(ram: &[u8], h: u32, gp: u32) -> Option<(u32, u32)> {
	let pre = dialog(ram, h, gp)?;
	let input = target(ram, pre + 0x84)?;
	let done = rd(ram, input + 0x5c)?;
	let result = rd(ram, input + 0x64)?;
	if done >> 16 != 0xaf91 || result >> 16 != 0xaf91
		|| rd(ram, input + 0x78)? != done || rd(ram, input + 0x7c)? != (0xaf82_0000 | (result & 0xffff))
		|| rd(ram, input + 0x74)? != 0x2402_0002 { return None; }
	let (a, b) = (gp.wrapping_add(imm(done)), gp.wrapping_add(imm(result)));
	(a & 3 == 0 && a.checked_add(4)? == b && rd(ram, a)? == 0 && rd(ram, b)? == 0).then_some((a, b))
}

pub(super) fn answer(c: &mut Cpu, h: u32, gp: u32, yes: bool) -> bool {
	let Some((done, result)) = words(&c.mem.ram, h, gp) else { return false };
	c.mem.wr32(done, 1);
	c.mem.wr32(result, if yes { 1 } else { 2 });
	crate::nm1_hush::tick(UiSound::Select);
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn confirmation_owns_input_until_the_original_handler_closes_it() {
		let mut root = Root::default();
		let mut b = 0;
		root.field(&[true; 9], 0, &mut b, None, |_| {});
		b = CROSS;
		assert_eq!(root.field(&[true; 9], 0, &mut b, None, |_| {}), Some(Act::Row(0)));
		assert_eq!(b, 0);
		b = CROSS;
		super::super::eat(&mut b);
		assert_eq!(b, 0, "holding the initial press cannot confirm");
		assert_eq!(root.question(&mut b, None), None);
		b = CROSS;
		assert_eq!(root.question(&mut b, None), None);
		assert_eq!(b, CROSS, "new confirm goes to the question, not the root");
		assert_eq!(root.question(&mut b, Some(Ask::Answer(false))), Some(Act::Answer(false)));
		assert_eq!(b, 0);
		b = TRIANGLE;
		assert_eq!(root.question(&mut b, None), None);
		assert_eq!(b, TRIANGLE);
		assert_eq!(root.field(&[true; 9], 0, &mut b, None, |_| {}), None, "held Back after cancel cannot leave pause");
	}

	#[test]
	fn detects_the_relocated_question_and_checks_both_reply_branches() {
		let mut ram = vec![0; 0x6000];
		let (h, gp, widget) = (0x100u32, 0x5000u32, 0x08b0u32);
		for (p, value) in [
			(h + 0x28, 0x0c00_0080u32), (h + 0x54, 0x8f88_b8b0),
			(0x20c, 0x9390_b890), (0x258, 0x2404_1031), (0x280, 0xa383_b890),
			(0x284, 0x0c00_0100), (0x45c, 0xaf91_c87c), (0x464, 0xaf91_c880),
			(0x474, 0x2402_0002), (0x478, 0xaf91_c87c), (0x47c, 0xaf82_c880),
		] {
			ram[p as usize..p as usize + 4].copy_from_slice(&value.to_le_bytes());
		}
		assert!(!up(&ram, h, widget));
		ram[0x890] = 2;
		assert!(up(&ram, h, widget));
		assert_eq!(words(&ram, h, gp), Some((0x187c, 0x1880)));
		ram[0x187c] = 1;
		assert_eq!(words(&ram, h, gp), None, "stale mouse answer");
		ram[0x187c] = 0;
		ram[0x47c] ^= 4;
		assert_eq!(words(&ram, h, gp), None, "different reply layout");
		ram[0x258] ^= 1;
		assert!(!up(&ram, h, widget), "unrelated box");
	}
}
