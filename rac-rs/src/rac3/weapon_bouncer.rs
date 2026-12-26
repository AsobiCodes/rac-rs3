//! PAL 0e64 and 0ece. Track the allocations separately from the capped generic
//! rockets. The split copies the parent's owner at 31de1c, including on swaps.
use super::{Frame, WfxPoint, active, index, mob, point, tracks, u32_at};
use rac_engine::viewer::wfx::{
	look_bouncer,
	rows::{Look, Src, WfxRow},
};

type V = [f32; 3];
const PARENT: u16 = 0x0e64;
const CHILD: u16 = 0x0ece;
const BASE: u8 = 0x13;

// 9001 PAL 31db70 (split) and 31f124..31f130 (child fire). Both branches
// of the size upgrade use the same ABGR. Keep the lookup by launch grade.
pub(super) fn dye(version: u8) -> Option<V> {
	let words = [0x7f60_a0ff_u32; 8];
	let [r, g, b, _] = words.get(version.checked_sub(1)? as usize)?.to_le_bytes();
	Some([r, g, b].map(|v| f32::from(v) / 255.))
}

pub(super) fn rows(i: u8, name: &'static str, rows: &mut Vec<WfxRow>) {
	look_bouncer::register(i);
	let look: &'static Look = Box::leak(Box::new(Look { name, parts: &[] }));
	for tag in [i, 32 + i, 64 + i] {
		rows.push(WfxRow {
			src: Src::Point(tag),
			look,
			hide: false,
		});
	}
}

#[derive(Clone, Copy)]
struct Bomb {
	key: (u32, u32, u16, u32),
	pos: V,
	id: u32,
	version: u8,
}

#[derive(Default)]
pub(super) struct State {
	last: Vec<Bomb>,
	next: Vec<Bomb>,
	serial: u32,
}

impl State {
	pub(super) fn clear(&mut self) {
		self.last.clear();
		self.next.clear();
	}

	fn observe(&mut self, ram: &[u8], rec: u32, held: Option<&Frame>) -> Option<(Bomb, bool)> {
		let class = mob::class_id(ram, rec)?;
		if !matches!(class, PARENT | CHILD) {
			return None;
		}
		let vars = u32_at(ram, rec + 0x68)? & 0x01ff_ffff;
		if vars < 0x10_0000 {
			return None;
		}
		let owner = u32_at(ram, rec + 0xb8)?;
		let key = (rec, vars, class, owner);
		let pos = mob::position(ram, rec).filter(|p| tracks::valid(*p))?;
		let old = self
			.last
			.iter()
			.find(|b| b.key == key && (0..3).map(|k| (b.pos[k] - pos[k]).powi(2)).sum::<f32>() <= 16.);
		if let Some(b) = old {
			return Some((Bomb { pos, ..*b }, false));
		}
		let parent = self
			.last
			.iter()
			.filter(|b| class == CHILD && b.key.2 == PARENT && b.key.3 == owner)
			.min_by(|a, b| {
				let d = |p: V| (0..3).map(|k| (p[k] - pos[k]).powi(2)).sum::<f32>();
				d(a.pos).total_cmp(&d(b.pos))
			});
		let version = parent
			.map(|b| b.version)
			.or_else(|| held.filter(|f| f.hand == owner).map(|f| f.version))?;
		self.serial = self.serial.wrapping_add(1);
		Some((
			Bomb {
				key,
				pos,
				id: self.serial,
				version,
			},
			true,
		))
	}

	pub(super) fn sample(&mut self, ram: &[u8], table: mob::Table, hand: Option<&Frame>, field: u64, out: &mut Vec<WfxPoint>) {
		let held = hand.filter(|f| f.base == BASE);
		let Some(i) = index(BASE) else {
			self.clear();
			return;
		};
		if held.is_none() && self.last.is_empty() {
			return;
		}
		self.next.clear();
		let start = out.len();
		for rec in (table.own_end..table.end).step_by(256) {
			if !active(ram, table, rec) {
				continue;
			}
			let Some((bomb, new)) = self.observe(ram, rec, held) else {
				continue;
			};
			let class = bomb.key.2;
			let mut p = point(32 + i, bomb.id, bomb.pos);
			p.rgb = dye(bomb.version);
			if class == CHILD {
				p.normal = Some([0.; 3]);
				// A cluster at one PAL origin, never an unrelated later 0070 dome.
				if new
					&& out[start..]
						.iter()
						.any(|q| q.pos == p.pos && q.tag == p.tag && q.normal == p.normal)
					&& !out[start..].iter().any(|q| q.pos == p.pos && q.tag == 64 + i)
				{
					out.push(WfxPoint {
						tag: 64 + i,
						normal: None,
						..p
					});
				}
			}
			if new && super::hits::log() {
				eprintln!(
					"[wfx launch] field {field} family 13 V{} class {class:04x} id {} at {:.2?}",
					bomb.version, bomb.id, p.pos
				);
			}
			out.push(p);
			self.next.push(bomb);
		}
		std::mem::swap(&mut self.last, &mut self.next);
	}
}

#[cfg(test)]
mod tests {
	#[test]
	fn all_eight_pal_grades_share_the_burst_dye() {
		for v in 1..=8 {
			assert_eq!(super::dye(v), Some([1., 160. / 255., 96. / 255.]));
		}
		assert_eq!(super::dye(0), None);
		assert_eq!(super::dye(9), None);
	}
}
