//! PAL particle selection. A near-hand sample gates a stream. More distant
//! particles must follow that sample, never the reticle or a guessed target.
use super::{Frame, WfxPoint, point, tint, tracks::valid};
use rac_engine::viewer::wfx::{
	look_discharge as style, look_energy, look_unit,
	rows::{Src, WfxRow},
};

pub(super) const ICE: u8 = 128;
#[path = "weapon_ry3no_colour.rs"] mod ry3no_colour; // g44
const CONTACT: u8 = 129;
const START: u8 = 130;
const COLD_FLASH: u8 = 131;

pub(super) fn rows(out: &mut Vec<WfxRow>) {
	let ice = style::flight(look_unit::flow("wfx_ice", "Cryogenic jet", style::WHITE), 0.42, 4.7, 1.15, 2);
	let hit = style::source(look_energy::hit_scaled("wfx_stream_tip", "Stream contact", style::WHITE, 0.37));
	let flash = style::source(look_unit::muzzle("wfx_stream_start", "Stream start", style::WHITE));
	for (tag, look) in [(ICE, ice), (CONTACT, hit), (START, flash), (COLD_FLASH, flash)] {
		out.push(WfxRow {
			src: Src::Point(tag),
			look,
			hide: false,
		});
	}
}

type V = [f32; 3];
fn d2(a: V, b: V) -> f32 {
	(0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}

#[derive(Clone, Copy)]
struct Sample {
	pos: V,
	rgb: V,
	weight: f32,
}

pub(crate) struct Stream {
	base: u8,
	version: u8,
	tag: u8,
	id: u32,
	tip: V,
	field: u64,
	cold: bool,
	shot: bool,
	samples: Vec<Sample>,
}

impl Stream {
	pub(super) fn new(f: &Frame, shot: bool, spare: Option<Self>) -> Option<Self> {
		let mut samples = spare.map(|s| s.samples).unwrap_or_default();
		samples.clear();
		Some(Self {
			base: f.base,
			version: f.version,
			tag: 32 + f.index,
			id: f.hand,
			tip: f.tip,
			field: f.field,
			cold: f.base == 0x11 && f.version >= 5,
			shot,
			samples,
		})
	}

	pub(crate) fn note(&mut self, s: &[u8]) {
		if s.len() < 28 || s[1] & 0x83 != 0 || s[7] == 0 || !matches!(s[3], 0x44 | 0x48) {
			return;
		}
		// First byte in sources.log is hexadecimal, the texture is decimal.
		let matches = match (self.base, s[0], s[2]) {
			(0x10, 0x35, 21)
			| (0x27, 0x2c, 18)
			| (0x2f, 0x2c, 43 | 44)
			| (0x37, 0x34, 0)
			| (0x3f | 0x4f, 0x2c, 0)
			| (0x5f, 0x61, 45)
			| (0x97, 0x2c, 24)
			| (0x7f, 0x61, 12) => true,
			(0x11, 0x6d, 0) => self.cold || s[4] > s[5] && s[5] >= s[6],
			(0x47, 0x2c, 33 | 34) => s[4] == 32 && s[5] == 64 && s[6] >= 128,
			(0x87, 0x17, 0) => s[4..7] == [127; 3],
			(0x8f, 0x4e, 45) => s[4] == 32 && s[5] == 32 && s[6] == 255,
			_ => false,
		};
		if !matches {
			return;
		}
		let pos = std::array::from_fn(|i| f32::from_le_bytes(s[16 + i * 4..20 + i * 4].try_into().unwrap()));
		if !valid(pos) || d2(pos, self.tip) > 96. * 96. {
			return;
		}
		let peak = s[4].max(s[5]).max(s[6]);
		if peak < 8 {
			return;
		}
		let rgb = std::array::from_fn(|i| f32::from(s[4 + i]) / f32::from(peak));
		self.samples.push(Sample {
			pos,
			rgb,
			weight: f32::from(s[7]),
		});
	}

	fn hue(&self, pos: V) -> V {
		let fallback = if self.cold { [0.16, 0.84, 1.] } else { tint(self.base).glow };
		self.hue_or(pos, fallback)
	}

	pub(super) fn coil(&self, version: u8, pos: V, previous: V) -> V {
		// Use this level's live 35/21 colour. Never borrow a new hand's palette.
		if self.base != 0x10 || self.version != version { return previous; }
		self.hue_or(pos, previous)
	}

	pub(super) fn hue_or(&self, pos: V, mut rgb: V) -> V { // g41
		let mut best = 0.;
		for s in &self.samples {
			let d = d2(pos, s.pos);
			let score = s.weight / (0.08 + d);
			if d < 1.44 && score > best && s.rgb.iter().copied().fold(1., f32::min) < 0.88 {
				best = score;
				rgb = s.rgb;
			}
		}
		rgb
	}

	pub(super) fn append(&self, points: &mut Vec<WfxPoint>) {
		if super::tracks::storm::family(self.base) { return; } // g42
		if super::shock_nitro::stream(self.base, self.version, self.tag, self.field, self.samples.iter().map(|s| (s.pos, s.rgb, s.weight)), points) { return; } // g43
		for p in points.iter_mut() {
			if self.base == 0x5f && p.tag == self.tag && super::rift::enabled() { continue; } // g41
			if super::ry3no::active(p.tag) { continue; } // g44
			if p.tag == self.tag - 32 || (self.base != 0x10 && p.tag == self.tag || self.base == 0x10 && p.tag == super::STORM_FLIGHT) && p.rgb.is_some() {
				p.rgb = Some(self.hue(p.pos));
				if self.cold && p.tag == self.tag - 32 {
					p.tag = COLD_FLASH;
				}
			}
		}
		let radius = match self.base {
			0x11 => 1.8,
			// Hydra arcs are individual 1195 actors, never one averaged particle beam.
			0x87 => 2.8,
			0x8f => 3.2,
			_ => return,
		};
		let mut sum = [0.; 3];
		let mut weight = 0.;
		let mut count = 0;
		for s in &self.samples {
			if d2(s.pos, self.tip) >= radius * radius {
				continue;
			}
			for i in 0..3 {
				sum[i] += s.weight * s.pos[i];
			}
			weight += s.weight;
			count += 1;
		}
		if count < (if self.base == 0x87 { 8 } else { 3 }) || weight <= 0. {
			return;
		}
		let mut at = sum.map(|x| x / weight);
		let mut path = [self.tip; 14];
		path[1] = at;
		let mut used = 2;
		let axis: V = std::array::from_fn(|i| at[i] - self.tip[i]);
		let len = d2(at, self.tip).sqrt();
		// Walk only connected samples down the stream. An isolated splash
		// across the room must never extend the ray through the room.
		if len <= 0.08 {
			return;
		}
		let lava = self.base == 0x11 && !self.cold;
		let mut extent = 0.0_f32;
		{
			let mut along = len;
			for _ in 0..12 {
				let mut next = along;
				let mut end = at;
				for s in &self.samples {
					let z = (0..3).map(|i| (s.pos[i] - self.tip[i]) * axis[i]).sum::<f32>() / len;
					let lateral = (d2(s.pos, self.tip) - z * z).max(0.);
					// Follow the local tangent of the falling jet. A single
					// straight chord cuts through the inside of a lava arc.
					let local = d2(s.pos, at);
					if self.base == 0x87 && z > 0. && z <= along + 0.8 && local < 3.24 {
						extent = extent.max(lateral.sqrt());
					}
					if z > next && z - along < 1.6 && (lava || lateral < 0.7) && local < 3.24 {
						next = z;
						end = s.pos;
					}
				}
				if next == along {
					break;
				}
				along = next;
				at = end;
				path[used] = at;
				used += 1;
			}
		}
		let rgb = match self.base {
			0x87 | 0x8f => tint(self.base).glow,
			_ => self.hue(at),
		};
		if super::hits::log() {
			eprintln!("[wfx stream] field {} family {:02x} at {:.2?} end {at:.2?}", self.field, self.base, self.tip);
		}
		if !self.shot {
			let mut flash = point(START, self.id, self.tip);
			flash.rgb = Some(rgb);
			points.push(flash);
		}
		let mut p = point(if self.cold { ICE } else { self.tag }, self.id, at);
		if d2(at, self.tip) > 0.0025 {
			p.to = Some(self.tip);
		}
		p.rgb = Some(rgb);
		let dense = self.base != 0x87
			&& d2(at, self.tip) > radius * radius
			&& self.samples.iter().filter(|s| d2(s.pos, at) < 0.36).take(2).count() == 2;
		if self.base == 0x8f && dense {
			p.normal = Some([0., 0., 1.]);
		}
		if lava {
			for (i, pair) in path[..used].windows(2).enumerate() {
				if d2(pair[0], pair[1]) < 0.0001 {
					continue;
				}
				let mut span = point(self.tag, self.id.wrapping_add(i as u32), pair[0]);
				span.to = Some(pair[1]);
				span.rgb = Some(rgb);
				points.push(span);
			}
		} else {
			if self.base == 0x87 {
				p.normal = Some([extent.min(d2(at, self.tip).sqrt() * 0.55), 0., 0.]);
			}
			points.push(p);
		}
		// Require multiple collocated samples at the far end. One trailing
		// speck is not an impact point.
		if dense {
			if lava {
				let id = (self.id ^ 0x5a5a_0000).wrapping_add((self.field / 4) as u32);
				points.push(point(super::hits::TAG + self.tag - 32, id, at));
			}
			let mut contact = point(CONTACT, self.id, at);
			contact.rgb = Some(rgb);
			points.push(contact);
		}
	}
}
