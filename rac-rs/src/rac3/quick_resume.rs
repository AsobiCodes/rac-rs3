//! Detect a quicksave parked in the null callback loop. This is separate
//! from the format and disc checks. See our notes.

const LOOP_END: u32 = 0xcc;

fn word(buf: &[u8], offset: usize) -> Option<u32> {
	Some(u32::from_le_bytes(buf.get(offset..offset.checked_add(4)?)?.try_into().ok()?))
}

fn stalled(pc: u32, ra: u32, callee: u32, ram: &[u8]) -> bool {
	if pc > LOOP_END + 4 || pc & 3 != 0 || callee != 0 || ra < 8 {
		return false;
	}
	// The zero page is padded to the first jump. Require the exact call,
	// loop and delay slot. A different early boot or kernel PC is valid.
	word(ram, ra as usize - 8) == Some(0x0060_f809)
		&& word(ram, LOOP_END as usize) == Some(0x0012_2cc8)
		&& word(ram, LOOP_END as usize + 4) == Some(0x0015_6340)
		&& ram[..LOOP_END as usize].iter().all(|&b| b == 0)
}

pub(super) fn live(m: &ee_oracle::Machine) -> bool {
	let c = &m.cpu;
	stalled(c.pc, c.r[31] as u32, c.r[3] as u32, &c.mem.ram)
}

pub(super) fn saved(files: &[(String, Vec<u8>)]) -> bool {
	let item = |name: &str| files.iter().find(|f| f.0 == name).map(|f| f.1.as_slice());
	let (Some(regs), Some(ram)) = (item("regs.bin"), item("eeMemory.bin")) else { return false };
	// oracle/statefile.rs packs 32 R5900 registers, hi/lo, CP0 and sa.
	if regs.len() != 1476 {
		return false;
	}
	let (Some(pc), Some(ra), Some(callee)) = (word(regs, 676), word(regs, 31 * 16), word(regs, 3 * 16)) else {
		return false;
	};
	stalled(pc, ra, callee, ram)
}
