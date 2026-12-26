//! [b159 Q1-1] (from build 79) PAL 0xb37. The base uses the second colour word and the detail uses the
//! first. GSPIX on 0167 and 0296 shows two FIX blends, even for an untextured
//! detail. The vertex alpha (0 then 1) is unrelated to these blend factors.
use crate::addrs::u32_at;

pub(super) struct Layers {
	pub base: [f32; 4],
	pub detail: [f32; 4],
	pub repeat: f32,
	pub detail_slot: Option<u32>,
}

/// Retain the game's lake program in Classic mode on the newly identified
/// materials. Previously native dust, lava and swamp keep their base draw.
pub(super) fn optional(level: u32) -> bool {
	matches!(level, 4 | 17)
}

fn colour(word: u32, textured: bool) -> Option<[f32; 4]> {
	let [r, g, b, weight] = word.to_le_bytes();
	if !(1..=128).contains(&weight) { return None; }
	// A modulated texture uses neutral grey 128. A plain pass sends the
	// vertex colour directly. Both use the same seven-bit blend denominator.
	let scale = if textured { 128.0 } else { 255.0 };
	Some([r as f32 / scale, g as f32 / scale, b as f32 / scale, weight as f32 / 128.0])
}

pub(super) fn read(ram: &[u8], p: u32, level: u32) -> Option<Layers> {
	let slot = u32_at(ram, p)?;
	let detail_slot = (slot != u32::MAX).then_some(slot);
	let base = u32_at(ram, p + 0x34)?;
	let detail = u32_at(ram, p + 0x30)?;
	let repeat = if optional(level) {
		let metres = f32::from_bits(u32_at(ram, p + 0x14)?);
		if !(1.0..=256.0).contains(&metres) { return None; }
		metres
	} else {
		// Different effects use this class too. Keep their original admission
		// rule until their packet layout has been identified.
		if base != 0x80808080 || detail >> 24 != 64 || detail_slot.is_none() { return None; }
		8.0
	};
	Some(Layers {
		base: colour(base, true)?,
		detail: colour(detail, detail_slot.is_some())?,
		repeat,
		detail_slot,
	})
}
