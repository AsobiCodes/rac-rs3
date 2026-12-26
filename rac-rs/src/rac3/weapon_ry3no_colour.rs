//! Stream::note already separates PAL 2c/24 and 2c/0. Do not recolour
//! a round launched at another upgrade when the hand changes.
use super::{Stream, WfxPoint};
use super::super::{hits, ry3no};

impl Stream {
	pub(in super::super) fn paint(&self, index: u8, version: u8, id: u32, dye: &mut [f32;3], points: &mut [WfxPoint]) {
		let tag = index + 32;
		if self.tag != tag || self.version != version || !ry3no::active(tag) { return; }
		let Some(p) = points.iter_mut().find(|p| p.tag == tag && p.id == id) else { return };
		*dye = self.hue_or(p.pos, p.rgb.unwrap_or(*dye));
		p.rgb = Some(*dye);
		if hits::log() {
			eprintln!("[wfx paint dye] field {} tag {tag} id {id} V{version} rgb {dye:?}", self.field);
		}
	}
}
