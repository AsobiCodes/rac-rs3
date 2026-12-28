//! Appearance only. The five 111-joint PAL body classes have distinct vertex counts.
//! Changing the local preview never changes armor stats, equipment or the save.
use crate::scene::MobyRec;
use rac_engine::viewer::{Gpu, studio};
use rac_formats::mobies::MobyClass;

mod face_probe;

const COUNTS: [usize; 5] = [5655, 5599, 5787, 5801, 6617];
const FIRST: u32 = 0x21_0000;
/// [P88 HELMET] Body key of the pilot's helmet (class 0x50a).
pub(super) const HELMET: u64 = 0x7f57_47e8_bea3_4c02;

pub(super) fn mark(level: u32, object: Option<u16>, c: &mut MobyClass) {
	// This body shares its rest geometry and rig with the unarmoured class.
	if let Some(id @ (0x1ba0 | 0x1ba3 | 0x1f07)) = object && studio::active(level as usize) {
		c.mesh.name = format!("studio-variant/{id:04x}");
		return;
	}
	if object != Some(0) || c.joints != 111 || !studio::active(level as usize) {
		return;
	}
	if let Some(equipped) = COUNTS.iter().position(|&n| n == c.mesh.positions.len()) {
		let look = std::env::var("RAC3_STUDIO_SUIT")
			.ok()
			.and_then(|x| x.parse::<usize>().ok())
			.filter(|&x| x < COUNTS.len())
			.unwrap_or(equipped);
		c.mesh.name = format!("costume/{look}");
	}
}
pub(super) fn wear(wardrobe: &mut studio::Wardrobe, unit: u32, c: &mut MobyClass, tex: &mut rac_engine::viewer::gpu::plan64::Images) -> bool {
	// Art only. All variants and their detachable visual groups share this PAL buffer.
	if crate::moby_parts::split(unit).0 == 0x19_1ed0 {
		studio::refine(c);
	}
	if let Some(look) = c
		.mesh
		.name
		.strip_prefix("costume/")
		.and_then(|s| s.parse::<u32>().ok())
		.filter(|&n| n < 5)
	{
		if wardrobe.wear(unit, look, FIRST + look * 64, c, tex) {
			return true;
		}
	}
	if rac_engine::devtune::f32("skin_off", 1.) > 0.5 {
		wardrobe.off(unit);
	}
	false
}
// The upper address bit below the part index is free in visual unit keys.
// This alias never goes into a game record, texture request or packet filter.
pub(super) fn alias(unit: u32) -> u32 { unit | 0x0200_0000 }
/// The class of a prop slot that nobody has: no unit lies at address 0.
pub(super) const NOBODY: u32 = 0x0200_0000;
pub(super) fn form(cast:&mut studio::Casting, unit:u32, base:&mut MobyClass)->Option<MobyClass> {
	// [P90] The menu model's buffer also holds the player's ship (its hull, class 0xd54): shut out only while the menu model is drawn natively.
	if unit==crate::wx2_menu::MENU_CLASS && crate::wx2_menu::on() || crate::moby_parts::split(unit).0==0x19_1ed0
		|| base.mesh.name.starts_with("costume/") || alias(unit)==unit {return None}
	cast.make(alias(unit),base)
}
pub(super) fn choose(cast:&mut studio::Casting, g:&Gpu, list:&[MobyRec], eye:Option<[f32;3]>)->Option<Vec<MobyRec>> {
	let [x,y,z,_]=g.studio_anchor;
	let items=instances(list);
	let active=cast.aim(g.level,g.fog_film,eye,[x,y,z],items);
	if rac_engine::devtune::f32("face_probe", 0.) > 0.5 {
		face_probe::selection(cast, g, list, active);
	}
	if !active {return None}
	Some(list.iter().cloned().map(|mut v| {
		let alt=alias(v.class);
		if cast.applies(alt,v.addr) && !v.additive && v.alpha>=64 {v.class=alt;}
		v
	}).collect())
}
pub(super) fn track(g: &mut Gpu, field: u64, list: &[MobyRec]) -> f64 {
	let t = (field as f64 + f64::from(crate::smooth::fraction().unwrap_or(1.)) - 1.) / 50.;
	if studio::active(g.level) {
		let origin = anchor(list);
		g.studio_anchor = [origin[0], origin[1], origin[2], t as f32];
	}
	t
}

pub(super) fn anchor(list: &[MobyRec]) -> [f32; 3] {
	list
			.iter()
			.filter(|m| m.class == m.hdr && m.pose.as_ref().is_some_and(|a| a.len() == 111))
			.min_by_key(|m| m.addr)
			.map_or([0.; 3], |m| m.pos)
}

pub(super) fn instances(list: &[MobyRec]) -> impl Iterator<Item = studio::Instance> + '_ {
	list.iter().filter(|v| !v.additive && v.alpha >= 64).map(|v| studio::Instance {
		alias: alias(v.class), id: v.addr, position: v.pos, scale: v.scale,
	})
}
