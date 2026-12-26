//! Pause-menu hero preview: preview keys, aux / actor / clip / view tables, the worn-item batch types, the
//! preview clock (`MenuHero`) and the pause panel camera size.

use super::*;

// The tables of R&C1's pause menu are data of its disc: an exe that only runs R&C3 has none of them (no R&C3 screen gives a panel-3 item id).
#[cfg(not(feature = "only-rc3"))]
mod disc_tables;
#[cfg(not(feature = "only-rc3"))]
pub use disc_tables::*;
#[cfg(feature = "only-rc3")]
pub(crate) const PANEL3_VIEW: [[f32; 8]; 1] = [[0.0; 8]];

/// The joint that holds the wrench (right wrist), and the wrench's in-hand sequence.
/// Preview key of the posed hero (+ item id for the hero with that item attached): the pause menu's big panel
/// (our notes "Item previews").
pub const HERO_PREVIEW: u32 = 0x10000;
/// Gold bolt class 1134, shown on the Galactic details page (frontend.rs `gold_preview`).
pub const GOLD_BOLT_PREVIEW: u32 = 1134;
/// Vertical tan-half-FOV a pause panel of w x h (512x448 units) shows (our notes "Menu
/// camera"): the frozen pause matrix maps 224 px to 0.63 * 0.756 (PAL); FUN_00276c50 renders into a pow2 target
/// (u = 7 up to 128, else the next power; v likewise; v shrinks while u + v > 17) centred on the view, then blits
/// the fit-aspect crop (flag 4) into the panel.
pub(crate) fn menu_tan_half_y(w: f32, h: f32) -> f32 {
	let (w, h) = (w.round().max(1.0) as i32, h.round().max(1.0) as i32);
	let lg = |x: i32| if x <= 128 { 7 } else { (8..31).find(|&n| 1 << n >= x).unwrap_or(30) };
	let (u, mut v) = (lg(w), lg(h));
	while u + v > 17 {
		v -= 1;
	}
	let rh = 1 << v;
	let src_h = if w < h { rh } else { rh - 2 * (rh / 2 - (h * rh) / (2 * w)) };
	src_h as f32 / 2.0 / 224.0 * 0.63 * 0.756
}

/// A pause hero preview item: the hero joint it rides, its bind mesh in the joint frame, its class and the view
/// row's mode (0 = pose-copy from the hero, else own itemseq pose with normalised attach columns).
pub struct HeroItem {
	pub joint: usize,
	pub mesh: Mesh,
	pub class: u32,
	pub mode: u8,
}

/// Preview key of the worn-item batch (boots, back item, extra items), drawn over the hero panel.
pub const HERO_WORN: u32 = 0x20000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WornKind {
	/// Boot moby at hero attach point 2 / 3 (feet slot).
	BootA,
	BootB,
	/// The back item (attach point 5).
	Back,
	/// An extra item by id (35 / 33 / 34).
	Extra(u8),
}

/// One candidate moby of the worn batch: its vertices are `range` of the batch mesh (collapsed to a point while the
/// part is not worn).
pub struct WornPart {
	pub kind: WornKind,
	pub class: u32,
	pub joint: usize,
	pub range: std::ops::Range<usize>,
	pub mesh: Mesh,
}

/// The worn batch of a level: every candidate part in batch order, and the hero joints of attach points 0x16 / 0x17
/// whose scale is zeroed while boots are worn.
#[derive(Default)]
pub struct WornSet {
	pub parts: Vec<WornPart>,
	pub total: usize,
	pub scale_joints: [Option<usize>; 2],
}

/// The pause hero preview's clock: a new item's clip fades in over 10 ticks from the pose at the switch
/// (FUN_002575d8(hero, clip, 0, 10, 5)); the clip plays `loops` times (0 = forever) then clip2 fades in from its end.
/// Stepped at 50 Hz from the time the item was selected.
pub struct MenuHero {
	pub id: u8,
	pub pa: anim::PropAnim,
	/// The item's own clock (hand or head moby, BRIDGE-19): its requested itemseq, then sequence 1 once it ends.
	pub item: Option<anim::PropAnim>,
	pub start: f32,
	pub ticks: u32,
	pub plays: u32,
	pub second: bool,
}

pub fn gpu_has_preview(scene: &Option<Scene>, key: u32) -> bool {
	scene.as_ref().is_some_and(|s| s.previews.contains_key(&key))
}
