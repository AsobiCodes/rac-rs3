use rac_engine::anim_decode::{FieldDecode, FrameSource, History, Inputs};
use std::sync::Arc;
pub(crate) type Decode<'a> = FieldDecode<'a, Rig, Frame>;
pub(crate) type Rigs = History<Rig>;

fn rig_inputs(ram: &[u8], class: u32) -> Option<Inputs<'_>> {
	let c = class as usize;
	let n = *ram.get(c.checked_add(8)?)? as u32;
	let header = [
		n,
		u32_at(ram, c.checked_add(20)?).ok()?,
		u32_at(ram, c.checked_add(24)?).ok()?,
		u32_at(ram, c.checked_add(36)?).ok()?,
	];
	let block = |base: u32, stride: usize| {
		if n == 0 {
			return Some(&ram[..0]);
		}
		let base = base as usize;
		ram.get(base..base.checked_add(stride.checked_mul(n as usize)?)?)
	};
	Some(Inputs {
		header,
		skeleton: block(header[1], 64)?,
		bones: block(header[2], 16)?,
	})
}

fn resolve_frame(ram: &[u8], class: u32, ptr: u32, seq: u8, idx: u8, joints: usize) -> R<FrameSource> {
	if ptr != 0 && ptr >> 28 == 0 {
		return Ok(FrameSource::Plain { at: ptr as usize, joints });
	}
	let seq = sequence_addr(ram, class, seq as usize)?;
	let word = u32_at(ram, seq + 0x1c + idx as usize * 4)?;
	Ok(if word >> 28 == 0 {
		FrameSource::Plain { at: word as usize, joints }
	} else {
		FrameSource::Compressed { seq, word, joints }
	})
}

fn decode_frame(ram: &[u8], src: FrameSource) -> R<Frame> {
	match src {
		FrameSource::Plain { at, joints } => parse_frame(ram, at, joints),
		FrameSource::Compressed { seq, word, joints } => frame_from_word(ram, seq, word, joints),
	}
}

pub(crate) fn cached_pose(cache: &mut Decode<'_>, moby: u32) -> R<Vec<[f32; 12]>> {
	let ram = cache.ram;
	let st = moby_anim(ram, moby)?;
	if st.class == 0 {
		return Err("moby has no class".into());
	}
	let rig = cache.rig(st.class, rig_inputs, rig_from_ram)?;
	let joints = rig.parents.len();
	let a = cache.frame(resolve_frame(ram, st.class, st.ptr_a, st.seq_a, st.frame_a, joints)?, decode_frame)?;
	let b = cache.frame(resolve_frame(ram, st.class, st.ptr_b, st.seq_b, st.frame_b, joints)?, decode_frame)?;
	let d =
		((st.frame_b as u32).wrapping_sub(st.frame_a as u32) & 0xfffe).wrapping_add((st.seq_a as u32).wrapping_sub(st.seq_b as u32));
	let fx = joint_records(ram, moby);
	let layers = read_layers(ram, moby, |at| cache.frame(FrameSource::Plain { at, joints }, decode_frame));
	evaluate(&rig, &a, &b, st.t.clamp(0.0, 1.0), d == 0, &fx, &layers)
}

#[cfg(test)]
mod cached_tests {
	use super::*;
	#[test]
	fn snapshot_precedes_invalid_sequence() {
		let ram = [0; 64];
		assert_eq!(
			resolve_frame(&ram, 0, 8, 255, 255, 1).unwrap(),
			FrameSource::Plain { at: 8, joints: 1 }
		);
		assert!(resolve_frame(&ram, 0, 0, 255, 255, 1).is_err());
	}
	#[test]
	fn zero_joint_tables_are_not_dereferenced() {
		let mut ram = [0; 64];
		ram[24..32].fill(255);
		let deps = rig_inputs(&ram, 4).unwrap();
		assert!(deps.skeleton.is_empty() && deps.bones.is_empty());
	}
}

#[cfg(test)]
#[test]
fn shared_frames_with_private_overrides() {
	fn word(r: &mut [u8], i: usize, w: u32) {
		r[i..i + 4].copy_from_slice(&w.to_le_bytes());
	}
	let mut ram = vec![0u8; 4096];
	ram[0x108] = 2;
	word(&mut ram, 0x114, 0x200);
	word(&mut ram, 0x118, 0x300);
	word(&mut ram, 0x124, 1024f32.to_bits());
	for base in [0x200, 0x240] {
		for off in [0, 20, 40] {
			word(&mut ram, base + off, 1f32.to_bits());
		}
	}
	for m in [0x400, 0x500] {
		word(&mut ram, m + 0x24, 0x100);
		word(&mut ram, m + 0x40, 0xffff0000);
		word(&mut ram, m + 0x58, 0x600);
		word(&mut ram, m + 0x5c, 0x600);
	}
	word(&mut ram, 0x554, 0x700);
	for off in [28, 32, 36, 40] {
		word(&mut ram, 0x700 + off, 1f32.to_bits());
	}
	word(&mut ram, 0x730, 3f32.to_bits());
	word(&mut ram, 0x550, 0x800);
	ram[0x802] = 1;
	word(&mut ram, 0x808, 0.5f32.to_bits());
	word(&mut ram, 0x80c, 0x900);
	ram[0x900] = 1;
	word(&mut ram, 0x838, 0x600);
	word(&mut ram, 0x83c, 0x620);
	let mut prior = Rigs::default();
	for (phase, edit) in [(0f32, None), (1.0, Some(0x31e)), (0.5, Some(0x202)), (0.5, None)] {
		if let Some(i) = edit {
			ram[i] ^= 1;
		}
		word(&mut ram, 0x544, phase.to_bits());
		let mut f = Decode::new(&ram, prior);
		for m in [0x400, 0x500] {
			let old = pose_from_ram(&ram, m).unwrap();
			let new = cached_pose(&mut f, m).unwrap();
			assert_eq!(bytemuck::cast_slice::<_, u8>(&old), bytemuck::cast_slice::<_, u8>(&new));
		}
		prior = f.finish();
	}
}
