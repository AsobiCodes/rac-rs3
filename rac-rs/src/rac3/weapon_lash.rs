//! PAL uses the ordered 183a links, then 183c at the end. Match the
//! allocation table itself. An unrelated loose weapon cannot start a lash.
use super::{Frame, WfxPoint, active, mob, point, tracks::valid, u32_at};

pub(super) use rac_engine::viewer::wfx::look_lash::TAG;
type V = [f32; 3];

// The sweep uses the existing TAG and the palette in FlashView. Keep the
// impact separate: it can outlive a switch of weapon or an upgrade.
pub(super) const HIT: u8 = 149;
pub(super) const TIP: u8 = 150;
pub(super) const FLASH: u8 = 151;

pub(super) fn red(version: u8) -> bool {
	matches!(version, 1 | 2) && rac_engine::devtune::f32("whip_red", 1.) > 0.5
}

pub(super) fn red_rows(rows: &mut Vec<super::WfxRow>) {
	use rac_engine::viewer::wfx::{look_lash, rows::{Look, Src}};
	let glow = look_lash::early_glow();
	// Reuse the profiled PC artwork, shape, timing and radiance. Give
	// every part its own baked hue, including untinted tips and sparks.
	let Some(index) = super::ALL.iter().position(|f| f.base == 0x7f) else { return };
	let index = index as u8;
	for (from, to) in [(index, FLASH), (32 + index, TIP), (super::hits::TAG + index, HIT)] {
		let Some(row) = rows.iter().find(|r| matches!(r.src, Src::Point(t) if t == from)) else { continue };
		let mut parts = row.look.parts.to_vec();
		for p in &mut parts {
			p.tinted = false;
			for c in &mut p.colour {
				let peak = c[0].max(c[1]).max(c[2]);
				c[..3].copy_from_slice(&glow.map(|v| v * peak));
			}
		}
		let look = Box::leak(Box::new(Look { name: row.look.name, parts: Box::leak(parts.into_boxed_slice()) }));
		rows.push(super::WfxRow { src: Src::Point(to), look, hide: false });
	}
}

pub(super) fn colour_points(frame: &Frame, points: &mut [WfxPoint]) {
	if frame.base != 0x7f || !red(frame.version) { return; }
	let glow = rac_engine::viewer::wfx::look_lash::early_glow();
	for p in points {
		if p.tag == frame.index { p.tag = FLASH; }
		else if p.tag == 32 + frame.index { p.tag = TIP; }
		else if p.tag != TAG { continue; }
		p.rgb = Some(glow);
	}
}
fn d2(a: V, b: V) -> f32 {
	(0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}

#[derive(Default)]
pub(super) struct Lash {
	pub(super) edges: Option<LashEdges>,
	map: Option<(u32, u32)>,
	slot: Option<u32>,
	trail: Option<u32>,
	pub(super) descriptors: Option<(u32, u32)>,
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

// The PAL strip copy is linked at a different address in each overlay.
// Check both loads, the source-to-destination spacing and a second use
// of the destination before trusting it. A miss disables only trail matching.
fn trail_buffer(ram: &[u8]) -> Option<(u32, u32)> {
	let code = ram.get(0x280000..0x480000)?;
	for (j, op) in code.chunks_exact(4).enumerate() {
		if op != 0x350820ffu32.to_le_bytes() { continue; }
		let pc = 0x280000 + j as u32 * 4;
		let dst = u32_at(ram, pc - 0xe4)?;
		let src = u32_at(ram, pc - 0xe0)?;
		if u32_at(ram, pc - 0xec)? != 0x3c020028 || u32_at(ram, pc - 0xe8)? != 0x3c030028
			|| dst >> 16 != 0x2445 || src >> 16 != 0x2463
			|| u32_at(ram, pc + 0x44)? != (0x26e40000 | (dst & 0xffff)) {
			continue;
		}
		let addr = |lo: u32| 0x280000u32.wrapping_add_signed(lo as i16 as i32);
		if addr(dst) == addr(src) + 0x140 && addr(dst) % 16 == 0 { return Some((addr(dst), pc)); }
	}
	None
}

// PAL draw -> strip builder -> texture lookup. Decode the slot table
// twice (creation and cached return) and the separate upload base word.
// Only cache the addresses: the game can change the payload between lists.
fn texture_addresses(ram: &[u8], pc: u32) -> Option<(u32, u32)> {
	let target = |at| {
		let op = u32_at(ram, at)?;
		let addr = (op & 0x03ff_ffff) << 2;
		(op >> 26 == 3 && (0x280000..0x600000).contains(&addr)).then_some(addr)
	};
	let strip = target(pc + 0x50)?;
	let tex = target(strip + 0x70)?;
	let address = |hi: u32, lo: u32, upper: u32, lower: u32| {
		let a = u32_at(ram, tex + hi)?;
		let b = u32_at(ram, tex + lo)?;
		(a >> 16 == upper && b >> 16 == lower).then_some((a << 16).wrapping_add_signed(b as i16 as i32))
	};
	let table = address(0x408, 0x410, 0x3c02, 0x2442)?;
	let again = address(0x550, 0x558, 0x3c02, 0x2442)?;
	let word = address(0x4f4, 0x4f8, 0x3c07, 0x8ce7)?;
	if table != again || table % 16 != 0 || word % 4 != 0 { return None; }
	ram.get(table as usize..)?.get(..44 * 16)?;
	u32_at(ram, word)?;
	Some((table, word))
}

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
fn draw_edges(ram: &[u8], hand: u32, owners: [u32; 9], trail_base: Option<u32>) -> LashEdges {
	let mut prev = joints(ram, hand).unwrap_or_default();
	let connector = owners.map(|rec| {
		let next = joints(ram, rec).unwrap_or_default();
		let edge = prev[0].zip(next[1]).map(|(a,b)| [a,b]);
		prev = next;
		edge
	});
	// The separate nine-point strip uses the copy made at PAL 003574c4.
	let read = |j: usize| -> Option<V> {
		let addr = trail_base? + 16 * j as u32;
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
			let linked = self.slot.and_then(|_| trail_buffer(ram));
			self.trail = linked.map(|(addr, _)| addr);
			self.descriptors = linked.and_then(|(_, pc)| texture_addresses(ram, pc));
			if super::hits::log() {
				let base = self.descriptors.and_then(|(_, word)| u32_at(ram, word));
				eprintln!("[wfx lash buffers] level {} trail {:x?} descriptors (table,word) {:x?} base {:x?}",
					f.level, self.trail, self.descriptors, base);
			}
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
			self.edges = Some(draw_edges(ram, f.hand, owners, self.trail));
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
