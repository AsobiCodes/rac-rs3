//! Pause-root routing for the PAL code reader. Read the original reader's
//! progress word and its table. Only PAL advances, resets or toggles the code.
use crate::nm2_pause::{imm, jal_target, INPUT_OFF};
use crate::pause_root::rd;

const CODE: [u32; 9] = [0x20, 0x80, 0x20, 0x80, 0x1000, 0x4000, 0x8000, 0x8000, u32::MAX];

// PAL Veldin 47fae8 calls 47ecc0 before normal root navigation. Recover
// gp from the page widget, so overlays with relocated small data also work.
fn progress(ram: &[u8], root: u32, widget: u32) -> Option<usize> {
	let h = root.checked_add(INPUT_OFF)?;
	let site = h.checked_add(0x20)?;
	let call = rd(ram, site)?;
	let list = rd(ram, h.checked_add(0x54)?)?;
	if call >> 26 != 3 || list >> 16 != 0x8f88 { return None; }
	let reader = jal_target(call, site);
	let count = rd(ram, reader + 0x20)?;
	let first = rd(ram, reader + 0x24)?;
	if count >> 16 != 0x8f85 || first >> 16 != 0x2786 { return None; }
	let gp = widget.wrapping_sub(imm(list));
	let table = gp.wrapping_add(imm(first));
	let cursor = gp.wrapping_add(imm(count));
	if table.checked_add(36)? != cursor { return None; }
	let n = rd(ram, cursor)? as usize;
	if !(1..8).contains(&n) { return None; }
	CODE.iter().enumerate().all(|(i, &v)| rd(ram, table + i as u32 * 4) == Some(v)).then_some(n)
}

// Circle and Square already survive Root::field. Reserve Square from
// the PC shortcut only for a matching press. Once the code has started,
// even a wrong direction has to reach PAL so its matcher can reset.
pub(crate) fn pass(ram: &[u8], root: u32, widget: u32, pad: u16) -> u16 {
	if pad & 0xf080 == 0 || rac_engine::devtune::f32("saber_pad", 0.) <= 0.5 { return 0; }
	let Some(n) = progress(ram, root, widget) else { return 0 };
	if pad == crate::modern_open::SQUARE && u32::from(pad) == CODE[n] {
		pad
	} else {
		pad & 0xf000
	}
}
