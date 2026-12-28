//! The armor members only replace geometry. The player's loaded hero class
//! supplies the skeleton, inverse bind matrices, scale and idle animation.
use crate::{addrs_moby, ram_anim};
use rac_formats::bytes::{f32_at, R};
use rac_formats::mobies::MobyClass;
use std::sync::OnceLock;

pub(super) struct Pose {
	matrices: Vec<[f32; 12]>,
	scale: f32,
}

/// One stable turntable pose for all tiers. A transition can precede
/// loading the skeleton. Retry on the next field until it is available.
pub(super) fn capture(slot: &OnceLock<Pose>, ram: &[u8]) {
	if slot.get().is_none() {
		if let Some(pose) = Pose::from_ram(ram) { let _ = slot.set(pose); }
	}
}

impl Pose {
	pub(super) fn from_ram(ram: &[u8]) -> Option<Self> {
		let hero = crate::omni_dyn::hero(ram)?;
		if addrs_moby::class_id(ram, hero)? != 0 { return None; }
		let anim = ram_anim::moby_anim(ram, hero).ok()?;
		let scale = f32_at(ram, anim.class as usize + 0x24).ok()?;
		if !scale.is_finite() || scale <= 0. { return None; }
		// Phoenix's vendor shows the base idle (sequence 0). Use its live
		// blend without any equipped-item layers or look overrides. Entering
		// from a different action uses the same class's first idle frame.
		let matrices = if anim.seq_a == 0 && anim.seq_b == 0 {
			let (rig, a, b, t, direct) = ram_anim::moby_frames(ram, hero).ok()?;
			ram_anim::pose_frames(&rig, &a, &b, t, direct)
		} else {
			ram_anim::pose_sequence(ram, anim.class, 0, 0, 0, 0.).ok()?
		};
		if !valid(&matrices) { return None; }
		Some(Self { matrices, scale })
	}

	/// attach() consumes a relative-offset class. Keep absolute RAM pointers
	/// out of it and provide just the fields the armor packet decoder uses.
	pub(super) fn header(&self) -> [u8; 0x50] {
		let mut header = [0; 0x50];
		header[8] = self.matrices.len() as u8;
		header[0x24..0x28].copy_from_slice(&self.scale.to_le_bytes());
		header
	}

	/// The equipped cosmetic supplies both geometry and its own per-face map slots.
	/// Never pair a replacement shell with a different tier's retail palette.
	pub(super) fn costume(&self,class:&mut MobyClass,tier:u32)->Option<R<super::Asset>> {
		let mut wardrobe=rac_engine::viewer::studio::Wardrobe::default();
		let mut maps=std::collections::HashMap::new();
		wardrobe.wear(0,tier,0x24_0000,class,&mut maps);
		let log = rac_engine::devtune::f32("menu_idle_log", 0.) > 0.5;
		if maps.is_empty() {
			if log { eprintln!("menu suit: tier={tier} fallback=retail"); }
			return None;
		}
		let basis=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
		let matrices=wardrobe.pose(0,0.,[0.;3],basis,&std::sync::Arc::new(self.matrices.clone()));
		if class.skin.iter().any(|s|s.joints.iter().any(|&i|i as usize>=matrices.len())) {return Some(Err("invalid preview rig".into()))}
		let (pos,normals)=rac_formats::anim::skin(class,&matrices);
		if log {
			eprintln!("menu suit: file={tier}.rskin crc32={:08x} vertices={} triangles={} maps={}",
				wardrobe.fingerprint(0), pos.len(), class.mesh.faces.len(), maps.len());
		}
		crate::orbit::hero::note(class, Some(wardrobe)); // [P86 UI]
		let mut mesh=std::mem::replace(&mut class.mesh,rac_formats::mesh::Mesh::new(String::new()));
		mesh.positions=pos;
		mesh.normals=normals;
		// Leave the material tag on U for the stage, as on the world mesh.
		Some(Ok((mesh,maps)))
	}

	pub(super) fn apply(&self, class: &mut MobyClass) -> R<()> {
		let n = class.mesh.positions.len();
		if class.joints != self.matrices.len() || class.skin.len() != n || class.normals.len() != n || n == 0 {
			return Err("armor mesh and hero rig disagree".into());
		}
		let (positions, normals) = rac_formats::anim::skin(class, &self.matrices);
		if !positions.iter().chain(&normals).flatten().all(|v| v.is_finite()) {
			return Err("invalid armor skinning result".into());
		}
		crate::orbit::hero::note(class, None); // [P86 UI]
		class.mesh.positions = positions;
		class.mesh.normals = normals;
		Ok(())
	}
}

fn valid(mats: &[[f32; 12]]) -> bool {
	// Each of the five armor packet sets references up to joint 110.
	if mats.len() != 111 || !mats.iter().flatten().all(|v| v.is_finite()) { return false; }
	let identity = [1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,1.,0.];
	// Reject both a still-empty skeleton and a bind-only animation buffer.
	mats.iter().filter(|mat| {
		mat[..3].iter().any(|v| v.abs() > 0.001)
			&& mat.iter().zip(identity).any(|(v, bind)| (v - bind).abs() > 0.001)
	}).count() > mats.len() / 2
}

#[cfg(test)]
pub(super) fn phoenix() -> Option<Vec<u8>> {
	let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../b48/q11.ram");
	std::fs::read(file).ok()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn unusable_pose_is_retryable() {
		let slot = OnceLock::new();
		capture(&slot, &[]);
		assert!(slot.get().is_none());
		assert!(!valid(&[[0.; 12]; 111]));
		assert!(!valid(&[[1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,1.,0.]; 111]));
		assert!(!valid(&[[f32::NAN; 12]; 111]));
	}

	#[test]
	fn phoenix_uses_idle_wrists_and_retries_after_loading() {
		let Some(mut ram) = phoenix() else { return };
		let slot = OnceLock::new();
		capture(&slot, &[]);
		capture(&slot, &ram);
		let pose = slot.get().expect("Phoenix hero pose");
		let hero = crate::omni_dyn::hero(&ram).unwrap();
		let anim = ram_anim::moby_anim(&ram, hero).unwrap();
		assert_eq!((anim.seq_a, anim.seq_b, anim.frame_a, anim.frame_b), (0, 0, 6, 7));
		let rig = ram_anim::rig_from_ram(&ram, anim.class).unwrap();
		assert_eq!(pose.matrices.len(), 111);
		for (joint, height) in [(56, 0.5194), (76, 0.5095)] {
			let wrist = ram_anim::joint_world(&rig, &pose.matrices, joint);
			assert!((wrist[11] - height).abs() < 0.002, "wrist {joint} {wrist:?}");
			assert!(wrist[11] < ram_anim::bind_world(&rig, joint)[11] - 0.3);
		}
		// Simulate arrival from another action in a private RAM copy.
		// The first idle frame comes from the compressed class data.
		ram[hero as usize + 0x42] = 0xff;
		let idle = Pose::from_ram(&ram).expect("idle during transition");
		for (joint, height) in [(56, 0.5237), (76, 0.5147)] {
			let wrist = ram_anim::joint_world(&rig, &idle.matrices, joint);
			assert!((wrist[11] - height).abs() < 0.002, "idle wrist {joint} {wrist:?}");
		}
	}
}

/// [P86 UI] The menus' own Ratchet: the disc's idle (orbit/hero.rs), no saved game, no player needed.
pub(super) fn menu(iso: &str) -> Option<Pose> {
	crate::orbit::hero::stand(iso).map(|(matrices, scale)| Pose { matrices, scale })
}
impl Pose {
	/// An item's own first frame; `apply` checks it against the mesh.
	pub(super) fn of(matrices: Vec<[f32; 12]>) -> Pose {
		Pose { matrices, scale: 1. }
	}
}
