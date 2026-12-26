use super::{WfxPoint, hits, mob, ry3no};
use rac_engine::viewer::wfx::look_ry3no;

// weapon_placed's existing 1ada light anchor above the root.
pub(super) const LIFT: f32 = 0.21;
pub(super) type Launch = Option<(u8,[f32;3])>;

pub(super) fn sample(ram: &[u8], rec: u32, prior: Launch, p: &mut WfxPoint) -> Launch {
	if !ry3no::active(p.tag) { return None; }
	let version = prior.map(|v| v.0).or_else(|| {
		crate::arsenal::current(ram, 0x57).map(|(_,level)| level)
	})?;
	let rgb = ry3no::dye(ram, rec, 0x57, version, prior.map(|v| v.1));
	p.rgb = Some(rgb);
	p.normal = ry3no::radius(ram, rec).and_then(|r| {
		let [_,side,up] = mob::rows(ram, rec)?;
		look_ry3no::axes(r,side,up)
	});
	if hits::log() {
		eprintln!("[wfx paint] 1ada rec {rec:08x} id {} V{version} pos {:?} bounds {:?} rgb {rgb:?}", p.id,p.pos,p.normal);
	}
	Some((version,rgb))
}
