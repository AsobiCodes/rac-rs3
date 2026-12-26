//! PAL persistent effects. A retail deployment can last past a Quick Select
//! change. Link it to the player when it appears and follow that allocation
//! until it is returned. A shop or a pause is not a destruction event.
use super::{WfxPoint, active, index, mob, point, tracks::valid, u32_at};

#[derive(Clone, Copy, PartialEq)]
struct Key {
	rec: u32,
	kind: u16,
	vars: u32,
	parent: u32,
}

#[derive(Clone, Copy)]
struct Unit {
	key: Key,
	launch: super::agents::Launch, // g44
	pos: [f32; 3],
	id: u32,
}

#[derive(Default)]
pub(super) struct Placed {
	pool: Option<u32>,
	stamp: Option<(u64, u32, u32, u32)>,
	prev: Vec<Unit>,
	next: Vec<Unit>,
	serial: u32,
}

impl Placed {
	pub fn sample(&mut self, ram: &[u8], table: mob::Table, field: u64, level: u32, out: &mut Vec<WfxPoint>) {
		if self.stamp != Some((field, level, table.start, table.end)) {
			self.prev.clear();
			self.pool = None;
		}
		self.stamp = field.checked_add(1).map(|k| (k, level, table.start, table.end));
		self.next.clear();
		let hand = u32_at(ram, 0x1a5de0).filter(|&p| active(ram, table, p));
		for rec in (table.own_end..table.end).step_by(256) {
			let Some(kind @ (0x1ada | 0x1366 | 0x186d)) = mob::class_id(ram, rec) else {
				continue;
			};
			if !active(ram, table, rec) {
				continue;
			}
			let Some((base, key, mut pos)) = unit(ram, rec, kind) else {
				continue;
			};
			let Some(tag) = index(base) else { continue };
			let prior = self
				.prev
				.iter()
				.find(|u| u.key == key && (0..3).all(|j| (u.pos[j] - pos[j]).abs() < 3.0));
			if prior.is_none() && hand != Some(key.parent) {
				continue;
			}
			let id = prior.map_or_else(
				|| {
					self.serial = self.serial.wrapping_add(1);
					self.serial
				},
				|u| u.id,
			);
			if prior.is_none() && super::hits::log() && matches!(kind, 0x1ada | 0x1366) {
				eprintln!("[wfx placed] field {field} class {kind:04x} id {id} at {pos:.2?}");
			}
			self.next.push(Unit { key, pos, id, launch: None }); // g44
			// The two small robots stand on their anchor. The shield's
			// anchor is already in its centre.
			pos[2] += match kind {
				0x1ada => 0.21,
				0x1366 => 0.40,
				_ => 0.0,
			};
			let mut p = point(32 + tag, id, pos);
			if kind == 0x1ada {
				self.next.last_mut().unwrap().launch = super::agents::sample(ram, rec, prior.and_then(|u| u.launch), &mut p); // g44
				p.to = prior
					.map(|u| [u.pos[0], u.pos[1], u.pos[2] + 0.21])
					.filter(|last| (0..3).map(|j| (pos[j] - last[j]).powi(2)).sum::<f32>() > 0.0001);
			} else if kind == 0x1366 {
				if self.pool.is_none() {
					self.pool = turret_pool(ram, rec);
				}
				if let Some(pool) = self.pool {
					turret_shots(ram, rec, pool, out);
				}
			}
			if kind == 0x186d && super::holo::sample(ram, rec, field, &mut p).is_none() {
				continue;
			}
			out.push(p);
		}
		// An upgraded Agent creates an independent 188f with the hand copied
		// from its parent. Keep it through a swap while that deployment exists.
		if self.next.iter().any(|u| u.key.kind == 0x1ada) {
			for rec in (table.own_end..table.end).step_by(256) {
				if mob::class_id(ram, rec) != Some(0x188f) || !active(ram, table, rec) {
					continue;
				}
				let parent = u32_at(ram, rec + 0xb8);
				if !self.next.iter().any(|u| u.key.kind == 0x1ada && Some(u.key.parent) == parent) {
					continue;
				}
				if let Some(pos) = mob::position(ram, rec).filter(|p| valid(*p)) {
					round(rec, pos, None, out);
				}
			}
		}
		std::mem::swap(&mut self.next, &mut self.prev);
	}
}

fn unit(ram: &[u8], rec: u32, kind: u16) -> Option<(u8, Key, [f32; 3])> {
	let vars = u32_at(ram, rec + 0x68)? & 0x01ff_ffff;
	if vars < 0x100000 {
		return None;
	}
	let (base, parent) = match kind {
		0x1ada => (0x57, u32_at(ram, rec + 0xb8)?),
		0x1366 => (0x15, u32_at(ram, rec + 0xb8)?),
		0x186d => (0x67, u32_at(ram, vars + 0x58)?),
		_ => return None,
	};
	let pos = mob::position(ram, rec).filter(|p| valid(*p))?;
	Some((base, Key { rec, kind, vars, parent }, pos))
}

pub(super) const ROUND: u8 = 138;

// Decode the overlay-local 100 x 0x30 pool once per deployment set.
// Check the multiply, owner load and loop bound before following any rows.
fn turret_pool(ram: &[u8], rec: u32) -> Option<u32> {
	let update = u32_at(ram, rec + 0x64)? & 0x01ff_ffff;
	if !(0x280000..0x480000).contains(&update) {
		return None;
	}
	let start = update.saturating_sub(0x2400);
	let code = ram.get(start as usize..(update + 0x3000) as usize)?;
	let at = code.chunks_exact(4).position(|w| w == 0x72c28000u32.to_le_bytes())? as u32 * 4 + start;
	let hi = u32_at(ram, at - 16)?;
	let lo = u32_at(ram, at - 8)?;
	if hi >> 16 != 0x3c03
		|| lo >> 16 != 0x2463
		|| u32_at(ram, at - 12)? != 0x24020030
		|| u32_at(ram, at + 4)? != 0x8e030024
		|| u32_at(ram, at + 0x250)? != 0x2ac20064
	{
		return None;
	}
	let base = (hi << 16).wrapping_add_signed(lo as i16 as i32);
	(base >= 0x100000 && base <= 0x0200_0000 - 4800 && base % 16 == 0).then_some(base)
}

fn turret_shots(ram: &[u8], rec: u32, pool: u32, out: &mut Vec<WfxPoint>) {
	for i in 0..100 {
		let slot = pool + 0x30 * i;
		if u32_at(ram, slot + 0x24) != Some(rec) {
			continue;
		}
		let Some(pos) = super::scatter::vec3(ram, slot) else { continue };
		let Some(step) = super::scatter::vec3(ram, slot + 0x10) else {
			continue;
		};
		if !(0.0001..=16.).contains(&step.iter().map(|x| x * x).sum::<f32>()) {
			continue;
		}
		round(slot, pos, Some(std::array::from_fn(|k| pos[k] - step[k])), out);
	}
}

fn round(id: u32, pos: [f32; 3], from: Option<[f32; 3]>, out: &mut Vec<WfxPoint>) {
	let mut p = point(ROUND, id, pos);
	p.to = from;
	p.rgb = Some([1., 0.43, 0.055]);
	out.push(p);
}
