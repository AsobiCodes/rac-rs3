//! A simulation record can have DRAWN=0 even though the game draws its
//! streak (1851, 1881 and 186b). Never resurrect its solid model here.
use super::{Frame, WfxPoint, point};
use crate::{addrs::u32_at, addrs_moby as mob};

type Vec3 = [f32; 3];
#[path = "weapon_storm.rs"] // g42
pub(super) mod storm; // g42

#[derive(Clone, Copy)]
enum Owner {
	Parent,
	Variable(u32),
	Volley,
	NearHand,
}

// Match by both family and class. Some upgraded items keep the base class,
// others switch. Do not infer the projectile class from the held model ID.
fn owner(base: u8, class: u16) -> Option<Owner> {
	Some(match (base, class) {
		(0x2f, 0x1851) => Owner::Variable(24),
		// [b73 E] Annihilator V3 flies 1894 too (runs b73E_a48: parent = hand, between hand and target). The 1897
		// records parented to the hand are NOT shots: six spawn at the blast point and drift ~1 m over 50 fields
		// (runs b73E_a24..a72), so they stay out of this table.
		(0x3f, 0x1894) | (0x97, 0x1873 | 0x1dce) => Owner::Variable(12),
		(0x87, 0x1872) => Owner::Variable(0x10),
		(0x87, 0x1893) => Owner::NearHand,
		(0x47, 0x1195) => Owner::Variable(0x40),
		(0x5f, 0x186b) | (0x6f, 0x186f) => Owner::Variable(56),
		// PAL 01: 345f1c calls 346cc8 and writes the hand to the
		// returned 0cf7's parent. Only the conditional 3465a0 path
		// calls 37d920 (186f). This is not a V5-only class swap.
		(0x6f, 0x0cf7) => Owner::Parent,
		(0x77, 0x185a) => Owner::Variable(84),
		// [b76 WE] the upgraded coil ball is 09a9 (runs b76WE_a_0317: Plasma Coil V8 held fire, parent = hand, 6 m out) [C one sample].
		(0x10, 0xa9b) | (0x10, 0x9a9) | (0x2f, 0x1881) | (0x7f, 0x183c) => Owner::Parent,
		(0x27, 0x1862 | 0x1883) => Owner::Volley,
		(0x37, 0x1e05) => Owner::NearHand,
		(0x4f, 0x1867) => Owner::Variable(0x174),
		_ => return None,
	})
}

pub fn supported(base: u8) -> bool {
	matches!(
		base,
		0x10 | 0x27 | 0x2f | 0x37 | 0x3f | 0x47 | 0x4f | 0x5f | 0x6f | 0x77 | 0x7f | 0x87 | 0x97
	)
}

pub fn valid(p: Vec3) -> bool {
	p.iter().all(|v| v.is_finite() && v.abs() < 16384.0)
}

fn dist2(a: Vec3, b: Vec3) -> f32 {
	(a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

#[derive(Clone, Copy)]
struct Track {
	// Retain the launch level, last sampled PAL hue and one previous field.
	version: u8,
	dye: Vec3,
	prior: Option<Vec3>,
	storm_sample: Option<(u8, u32)>, // g42
	storm: bool,
	index: u8,
	key: (u32, u32, u16),
	id: u32,
	pos: Vec3,
}

#[derive(Default)]
pub(super) struct Tracks {
	shock_nitro: super::shock_nitro::Trails, // g43
	previous: Vec<Track>,
	next: Vec<Track>,
	birth: u8,
	serial: u32,
	/// [b73 E] Shots that left the list in the last `ENDED` fields: (last place, family index, age, class).
	ended: Vec<(Vec3, u8, u8, u16)>,
	/// [b76 WE] This field's shots whose record is really gone (or taken by another object): their last places and launch versions (hits).
	gone: Vec<(u8, Vec3, bool, u8)>,
}

/// Fields a finished shot can still own a blast that appears beside it.
const ENDED: u8 = 6;

impl Tracks {
	pub(super) fn rift_record(&self, id: u32) -> Option<(u8, u32, u32)> { self.previous.iter().find(|t| t.id == id && t.key.2 == 0x186b).map(|t| (t.version, t.key.0, t.key.1)) } // g41
	pub(super) fn coil_colour(&mut self, stream: &super::Stream, points: &mut [WfxPoint]) {
		for t in &mut self.previous { stream.paint(t.index, t.version, t.id, &mut t.dye, points); } // g44
		for t in self.previous.iter_mut().filter(|t| t.key.2 == 0xa9b && !t.storm) {
			let Some(p) = points.iter_mut().find(|p| {
				p.id == t.id && (p.tag == 32 + t.index || p.tag == super::hits::TAG + t.index)
			}) else { continue };
			t.dye = stream.coil(t.version, p.pos, t.dye);
			p.rgb = Some(t.dye);
			if super::hits::log() {
				eprintln!("[wfx coil] rec {:08x} id {} V{} tag {} at {:?} from {:?} radius/axis {:?} rgb {:?}",
					t.key.0, t.id, t.version, p.tag, p.pos, p.to, p.normal, t.dye);
			}
		}
	}

	pub(super) fn remember_colour(&mut self, points: &[WfxPoint]) {
		for t in self.previous.iter_mut().filter(|t| matches!(t.key.2, 0x1862 | 0x1883 | 0x1873 | 0x1dce | 0x1867)) {
			if let Some(c) = points.iter().find(|p| p.tag == 32 + t.index && p.id == t.id).and_then(|p| p.rgb) {
				t.dye = c;
			}
		}
	}

	pub fn clear(&mut self) {
		self.shock_nitro = Default::default(); // g43
		self.previous.clear();
		self.next.clear();
		self.ended.clear();
		self.gone.clear();
		self.birth = 0;
	}

	/// [b76 WE] The last places of the shots that ended this field (record gone, not just dropped by the follow limit).
	pub fn gone(&self) -> &[(u8, Vec3, bool, u8)] {
		&self.gone
	}

	fn note_gone(&mut self, ram: &[u8], current: Option<&Frame>, out: &mut Vec<WfxPoint>) {
		for t in &self.previous {
			if !crate::weapon_options::enabled(t.index as usize) { continue; }
			if self.next.iter().any(|n| n.key == t.key) {
				continue;
			}
			let (rec, vars, class) = t.key;
			// Retiring the whip on unequip is not a contact.
			if class == 0x183c && current.is_none_or(|f| f.index != t.index) { continue; }
			let alive = mob::class_id(ram, rec) == Some(class)
				&& ram.get((rec + mob::SLOT) as usize).is_some_and(|s| *s < 0xfd)
				&& u32_at(ram, rec + 0x68).map(|v| v & 0x01ff_ffff) == Some(vars);
			if !alive && !matches!(class, 0xa9b | 0x9a9 | 0x1862 | 0x1883) {
				if super::rift::retire(class, t.index, t.id, t.pos, out) { continue; } // g41
				self.gone.push((t.index, t.pos, t.storm, t.version));
			}
		}
	}

	/// [b73 E] The family index of the followed shot (live, or gone in the last few fields) nearest to `p`, within `r` m.
	pub fn near(&self, p: Vec3, r: f32) -> Option<(u8, u16)> {
		let live = self.previous.iter().map(|t| (t.pos, t.index, t.key.2));
		let gone = self.ended.iter().map(|e| (e.0, e.1, e.3));
		live.chain(gone)
			.map(|(q, i, c)| (dist2(p, q), (i, c)))
			.filter(|(d, (i, _))| *d <= r * r && crate::weapon_options::enabled(*i as usize) && super::blasts::spec(crate::arsenal::ALL[*i as usize].base).is_some())
			.min_by(|a, b| a.0.total_cmp(&b.0))
			.map(|(_, key)| key)
	}

	fn note_ended(&mut self) {
		for e in &mut self.ended {
			e.2 += 1;
		}
		self.ended.retain(|e| e.2 < ENDED);
		for t in &self.previous {
			if super::blasts::spec(crate::arsenal::ALL[t.index as usize].base).is_some()
				&& crate::weapon_options::enabled(t.index as usize)
				&& !self.next.iter().any(|n| n.key == t.key) {
				self.ended.push((t.pos, t.index, 0, t.key.2));
			}
		}
	}

	pub fn sample(&mut self, ram: &[u8], current: Option<&Frame>, same_hand: bool, shot: bool, out: &mut Vec<WfxPoint>) {
		self.gone.clear();
		self.next.clear();
		self.birth = if shot {
			4
		} else if same_hand {
			self.birth.saturating_sub(1)
		} else {
			0
		};
		if let Some(f) = current.filter(|f| supported(f.base)) {
			self.acquire(ram, f, out);
		}

		// After a switch, only keep allocations we already proved belonged
		// to the player. Never bind a new shot to a retired hand.
		for &old in &self.previous {
			if current.is_some_and(|f| f.index == old.index) || !crate::weapon_options::enabled(old.index as usize) {
				continue;
			}
			let (rec, vars, class) = old.key;
			if matches!(class, 0x183c | 0x186f | 0x0cf7 | 0x1195)
				|| !ram.get((rec + mob::SLOT) as usize).is_some_and(|s| *s < 0xfd)
				|| mob::class_id(ram, rec) != Some(class)
				|| u32_at(ram, rec + 0x68).map(|p| p & 0x01ff_ffff) != Some(vars)
			{
				continue;
			}
			let Some(pos) = mob::position(ram, rec).filter(|p| valid(*p) && dist2(*p, old.pos) <= 16.) else {
				continue;
			};
			let mut p = point(if old.storm { super::STORM_FLIGHT } else { 32 + old.index }, old.id, pos);
			p.to = (dist2(pos, old.pos) > 0.0004).then_some(old.pos);
			p.rgb = Some(old.dye);
			if class == 0xa9b { p.to = old.prior.or(p.to); }
			super::ry3no::flight(ram, old.key, old.version, &mut p); // g44
			super::contact::publish(ram, old.key, p, out);
			self.next.push(Track { pos, prior: Some(old.pos), ..old });
		}
		self.shock_nitro.update(ram, self.next.iter().map(|t| (t.key, t.id, t.index, t.version)), out); // g43
		self.note_ended();
		if let Some(f) = current.filter(|_| super::hits::log()) {
			for &(pos, _, age, class) in &self.ended {
				if age == 0 && matches!(class, 0x185a | 0x1894 | 0x0e64 | 0x0ece | 0x1873 | 0x1dce) {
					eprintln!("[wfx retire] field {} class {class:04x} last {pos:.2?}", f.field);
				}
			}
		}
		self.note_gone(ram, current, out);
		std::mem::swap(&mut self.previous, &mut self.next);
	}

	fn acquire(&mut self, ram: &[u8], f: &Frame, out: &mut Vec<WfxPoint>) {
		let first = out.len();
		let mut launch = None;
		for rec in (f.table.own_end..f.table.end).step_by(256) {
			let Some(class) = mob::class_id(ram, rec) else { continue };
			let Some(kind) = owner(f.base, class) else { continue };
			let Some((track, from)) = self.follow(ram, f, rec, class, kind) else {
				continue;
			};
			// A head is visible even on its first or stationary field.
			// Do not draw an unlit idle whip tip between swings.
			if f.base != 0x7f || from.is_some() || self.birth > 0 {
				let mut p = point(if track.storm { super::STORM_FLIGHT } else { 32 + f.index }, track.id, track.pos);
				p.to = from.or_else(|| {
					(self.birth > 0
						&& dist2(track.pos, f.tip) < (if f.base == 0x10 { 36. } else { 9. })
						&& dist2(track.pos, f.tip) > 0.0004)
						.then_some(f.tip)
				});
				p.rgb = Some(track.dye);
				if class == 0x186b && super::rift::enabled() && track.prior.is_some() { p.to = from; } // g41
				let before = out.len();
				super::ry3no::flight(ram, track.key, track.version, &mut p); // g44
				super::contact::publish(ram, track.key, p, out);
				if out.len() > before && !self.previous.iter().any(|old| old.id == track.id) {
					match class {
						0x1862 | 0x1883 => launch = super::scatter::vec3(ram, track.key.1),
						0x186f => launch = from,
						0x0cf7 => launch = Some(f.tip),
						0x1872 | 0x1893 => launch = Some(f.tip),
						_ => {}
					}
				}
			}
			self.next.push(track);
		}
		// The first displayed field can already contain the shot. Recover
		// one muzzle from the live actors, never one per ray or per redraw.
		if let Some(origin) = launch.filter(|v| dist2(*v, f.tip) < 6.25) {
			if f.base == 0x27 && super::hits::log() {
				let rays = out[first..].iter().filter(|p| p.tag == 32 + f.index).count();
				eprintln!("[wfx fan] field {} family 27 rays {rays}", f.field);
			}
			if self.birth == 0 && !out[..first].iter().any(|p| p.tag == f.index) {
				let mut p = point(f.index, f.field as u32, origin);
				p.rgb = Some(super::tint(f.base).glow);
				out.push(p);
			}
		}
	}

	fn follow(&mut self, ram: &[u8], f: &Frame, rec: u32, class: u16, kind: Owner) -> Option<(Track, Option<Vec3>)> {
		if *ram.get((rec + mob::SLOT) as usize)? >= 0xfd {
			return None;
		}
		let pos = mob::position(ram, rec).filter(|p| valid(*p))?;
		let vars = u32_at(ram, rec + 0x68)? & 0x01ff_ffff;
		if !(0x10_0000..0x0200_0000).contains(&vars) {
			return None;
		}
		let key = (rec, vars, class);
		// Slots recycle. Check the allocation and continuity, then use a
		// fresh feed ID on a jump so smoothing cannot bridge the gap.
		let max_step2 = if f.base == 0x6f { 256. * 256. } else { 16.0 };
		let prev = self.previous.iter().find(|p| p.key == key && dist2(pos, p.pos) <= max_step2).copied();
		let owned = match kind {
			Owner::Parent => u32_at(ram, rec + 0xb8)? == f.hand,
			Owner::Variable(off) => {
				u32_at(ram, vars + off)? == f.hand
					// PAL 0152 stores the shooter at both +38 and parent.
					// A hero-owned segment also needs a measured hand origin.
					|| class == 0x186f && (u32_at(ram, rec + 0xb8) == Some(f.hand)
						|| u32_at(ram, vars + off) == Some(f.table.start)
							&& flux_origin(ram, vars, pos).is_some_and(|o| dist2(o, f.tip) < 4.))
					|| matches!(class, 0x1873 | 0x1dce) && u32_at(ram, rec + 0xb8) == Some(f.hand)
					|| class == 0x1867 && (prev.is_some() || self.birth > 0 && dist2(pos, f.tip) < 4.)
			}
			// The 23 sample pellets store the same launch point at +0.
			Owner::Volley => {
				let origin = [
					f32::from_bits(u32_at(ram, vars)?),
					f32::from_bits(u32_at(ram, vars + 4)?),
					f32::from_bits(u32_at(ram, vars + 8)?),
				];
				let life = if class == 0x1883 { 17 } else { 12 };
				let live = u32_at(ram, vars + 0x38).is_some_and(|n| n > 0 && n <= life);
				prev.is_some() || valid(origin) && live && dist2(f.tip, origin) < 4.
					&& (self.birth > 0 || dist2(mob::position(ram, f.hand)?, origin) < 4.)
			}
			// 1893 carries a source class instead of a hand pointer. Require
			// that class and a near-hand birth even when the inventory is empty.
			Owner::NearHand => {
				prev.is_some()
					|| dist2(pos, f.tip) < 4.0 && if class == 0x1893 {
						u32_at(ram, vars + 0x64)? == u32::from(mob::class_id(ram, f.hand)?)
					} else { self.birth > 0 }
			}
		};
		if !owned {
			return None;
		}
		let id = prev.map_or_else(
			|| {
				self.serial = self.serial.wrapping_add(1);
				self.serial
			},
			|p| p.id,
		);
		let from = if class == 0x186f {
			// A single field can cover the entire path. The path record
			// itself supplies both ends. Light the actual span, including the muzzle.
			flux_origin(ram, vars, pos)
		} else if class == 0x0cf7 {
			// Its variables +20 are flags, not 186f's beam origin.
			prev.map(|p| p.pos).or(Some(f.tip)).filter(|&p| (0.0004..=256. * 256.).contains(&dist2(p, pos)))
		} else {
			prev.filter(|p| dist2(pos, p.pos) > 0.0004).map(|p| p.pos)
		};
		if prev.is_none() && super::hits::log() {
			eprintln!(
				"[wfx launch] field {} family {:02x} V{} class {:04x} id {} at {:.2?}",
				f.field, f.base, f.version, class, id, pos
			);
		}
		let storm = prev.map_or(f.base == 0x10 && f.version >= 5, |p| p.storm);
		let from = if class == 0xa9b { prev.and_then(|t| t.prior).or(from) } else { from };
		Some((
			Track {
				version: prev.map_or(f.version, |t| t.version),
				dye: prev.map_or_else(|| if f.base == 0x27 { super::shock_nitro::dye(f.version) }
					else { super::tint(f.base).glow }, |t| t.dye),
				prior: prev.map(|t| t.pos),
				storm_sample: prev.and_then(|t| t.storm_sample), // g42
				storm,
				index: f.index,
				key,
				id,
				pos,
			},
			from,
		))
	}
}

/// A debit is the fire event even on the no-target branch (346d24)
/// or a hit that retires inside one PAL tick. Draw just the near-barrel
/// discharge in that case, with no synthetic actor, hit or end flare.
pub(super) fn flux_discharge(ram: &[u8], f: &Frame, out: &mut Vec<WfxPoint>) {
	let tag = 32 + f.index;
	let measured = out.iter().any(|p| p.tag == tag && p.to.is_some_and(|b| dist2(b, p.pos) > 0.0004));
	if !measured {
		let Some([_, axis, _]) = mob::rows(ram, f.hand) else { return };
		let len = dist2(axis, [0.; 3]).sqrt();
		if !(0.89..1.1).contains(&len) { return; }
		let length = rac_engine::viewer::wfx::look_power::tune("wfx_flux_discharge_m", 3.).min(4.);
		if length < 0.02 { return; }
		let mut p = point(tag, f.field as u32 | 0x8000_0000, std::array::from_fn(|i| f.tip[i] - axis[i] * length / len));
		p.to = Some(f.tip);
		p.rgb = Some(super::tint(f.base).glow);
		p.normal = Some([0., 0., -1.]); // open-ended muzzle segment
		out.push(p);
	}
	if super::hits::log() {
		let proof = if measured { "actor" } else { "debit-axis" };
		eprintln!("[wfx beam] field {} family 6f V{} proof {proof}", f.field, f.version);
	}
}

fn flux_origin(ram: &[u8], vars: u32, pos: Vec3) -> Option<Vec3> {
	let origin = [
		f32::from_bits(u32_at(ram, vars + 0x20)?),
		f32::from_bits(u32_at(ram, vars + 0x24)?),
		f32::from_bits(u32_at(ram, vars + 0x28)?),
	];
	if !valid(origin) {
		return None;
	}
	let length = dist2(pos, origin).sqrt();
	if !(0.1..=256.0).contains(&length) {
		return None;
	}
	Some(origin)
}
