//! PAL uses the ordered 183a links, then 183c at the end. Match the
//! allocation table itself. An unrelated loose weapon cannot start a lash.
use super::{Frame, WfxPoint, active, mob, point, tracks::valid, u32_at};

pub(super) use rac_engine::viewer::wfx::look_lash::TAG;
type V = [f32; 3];
fn d2(a: V, b: V) -> f32 {
	(0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}

#[derive(Default)]
pub(super) struct Lash {
	pub(super) edges: Option<LashEdges>,
	map: Option<(u32, u32)>,
	slot: Option<u32>,
	last: Option<(u64, u32, V)>,
}
fn locate(ram: &[u8]) -> Option<u32> {
	let code = ram.get(0x280000..0x480000)?;
	let j = code.chunks_exact(4).position(|x| x == 0x2404183cu32.to_le_bytes())? as u32 * 4 + 0x280000;
	if u32_at(ram, j + 4)? != 0x2404183a {
		return None;
	}
	let hi = u32_at(ram, j - 0x58)?;
	let lo = u32_at(ram, j - 0x54)?;
	if hi >> 16 != 0x3c10 || lo >> 16 != 0x2610 {
		return None;
	}
	let slot = (hi << 16).wrapping_add_signed(lo as i16 as i32);
	(0x100000..0x1ffff00).contains(&slot).then_some(slot)
}
use rac_engine::viewer::wfx::feed::LashEdges;

// 0043afb8 / 00440418. joint_world already applies the class scale / 1024.
// Only apply the instance-to-class ratio, then the moby's three basis rows.
fn joints(ram: &[u8], rec: u32) -> Option<[Option<V>; 2]> {
	use crate::ram_anim;
	let rig = ram_anim::rig_from_ram(ram, mob::class_header(ram, rec)?).ok()?;
	if rig.parents.is_empty() || !(rig.unit > 0.) { return None; }
	let pose = ram_anim::pose_from_ram(ram, rec).ok()?;
	let scale = mob::scale(ram, rec)? / (1024. * rig.unit);
	let pos = mob::position(ram, rec)?;
	let rows = mob::rows(ram, rec)?;
	Some(std::array::from_fn(|j| {
		pose.get(j)?;
		let m = ram_anim::joint_world(&rig, &pose, j);
		let p = std::array::from_fn(|k| pos[k] + scale * (rows[0][k]*m[3] + rows[1][k]*m[7] + rows[2][k]*m[11]));
		valid(p).then_some(p)
	}))
}
fn draw_edges(ram: &[u8], hand: u32, owners: [u32; 9]) -> LashEdges {
	let mut prev = joints(ram, hand).unwrap_or_default();
	let connector = owners.map(|rec| {
		let next = joints(ram, rec).unwrap_or_default();
		let edge = prev[0].zip(next[1]).map(|(a,b)| [a,b]);
		prev = next;
		edge
	});
	// The separate nine-point strip uses the copy made at PAL 003574c4.
	let read = |j: usize| -> Option<V> {
		let addr = 0x00282c40 + 16 * j as u32;
		let f = |k: u32| u32_at(ram, addr + k).map(f32::from_bits);
		let p = [f(0)?, f(4)?, f(8)?];
		valid(p).then_some(p)
	};
	let trail = std::array::from_fn(|j| Some([read(j)?, read(j+1)?]));
	LashEdges { connector, trail }
}

impl Lash {
	pub fn sample(&mut self, ram: &[u8], f: &Frame, shot: bool, out: &mut Vec<WfxPoint>) -> Option<()> {
		self.edges = None;
		if self.map != Some((f.level, f.table.start)) || (shot && self.slot.is_none()) {
			self.map = Some((f.level, f.table.start));
			self.slot = locate(ram);
			self.last = None;
		}
		let base = self.slot?;
		let mut path = [[0.; 3]; 10];
		let mut owners = [0u32; 9];
		path[0] = mob::position(ram, f.hand).filter(|v| valid(*v))?;
		for j in 1..=9 {
			let rec = u32_at(ram, base + (j - 1) * 4)?;
			if !active(ram, f.table, rec) || mob::class_id(ram, rec)? != if j == 9 { 0x183c } else { 0x183a } {
				return None;
			}
			let p = mob::position(ram, rec).filter(|v| valid(*v))?;
			path[j as usize] = p;
			owners[j as usize - 1] = rec;
		}
		let moving = self.last.is_some_and(|(k, hand, v)| k.checked_add(1) == Some(f.field) && hand == f.hand && d2(v, path[9]) > 0.0004);
		self.last = Some((f.field, f.hand, path[9]));
		if super::hits::log() {
			eprintln!("[wfx lash owners] field {} 183a[0..8] 183c[8] {owners:08x?}", f.field);
			eprintln!("[wfx lash] field {} hand {:08x} active {} links {:?}", f.field, f.hand, shot || moving, path);
		}
		if !shot && !moving {
			return Some(());
		}
		if rac_engine::gfx::graphics().enhanced() && rac_engine::wfx_option::enabled() {
			self.edges = Some(draw_edges(ram, f.hand, owners));
		}
		let centre = super::index(0x16)
			.and_then(|tag| out.iter().find(|p| p.tag == 32 + tag))
			.map_or(path[0], |p| p.pos);
		// Identity comes from the PAL allocation, not separation. During
		// the crack a long span or two coincident knots must keep their IDs.
		for (j, pair) in path.windows(2).enumerate() {
			let mut p = point(TAG, f.hand.wrapping_add(j as u32), pair[0]);
			p.to = Some(pair[1]);
			// A folded sweep can bring even the very last links back over
			// the player. Measure clearance from the bubble or grip, not just link order.
			let clearance = d2(pair[0], centre).min(d2(pair[1], centre)).sqrt();
			p.normal = Some([j as f32 / 9., (j + 1) as f32 / 9., clearance]);
			out.push(p);
		}
		Some(())
	}
}
