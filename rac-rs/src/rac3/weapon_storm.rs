//! PAL 2f..36. This is a child of tracks so the actor's validated owner,
//! allocation, launch version and previous position stay in one place.
use super::super::{ALL, Events, Frame, Src, Stream, WfxPoint, WfxRow, hits, mob, point, scatter, tint};
use super::{Track, Vec3, dist2, u32_at};
use rac_engine::viewer::wfx::look_storm::{self, Phase};

const BASE: u8 = 0x2f;
const WAKE: u8 = 146;

pub(in super::super) fn family(base: u8) -> bool {
	base == BASE
}

pub(in super::super) fn rows(out: &mut Vec<WfxRow>) {
	let Some((index, f)) = ALL.iter().enumerate().find(|(_, f)| family(f.base)) else {
		return;
	};
	let i = index as u8;
	let tags = [i, 32 + i, hits::TAG + i, WAKE];
	look_storm::register(tags);
	for (tag, phase) in tags
		.into_iter()
		.zip([Phase::Muzzle, Phase::Flight, Phase::Contact, Phase::Wake])
	{
		out.push(WfxRow {
			src: Src::Point(tag),
			look: look_storm::look(f.name, phase),
			hide: false,
		});
	}
}

// These are optical scales, not collision radii. Both updates test lines.
// The small card at 36161c takes .20. The 1881 strip at 38ba30 writes
// .05 per side, consumed at 38bc78 / 38bd18. Both contacts use the .40
// amber particle at 361a1c / 38c064. Muzzle draws at 3a6c10 / 3278d8.
fn optics(version: u8, phase: Phase) -> Vec3 {
	let high = version >= 5;
	let size = match phase {
		Phase::Muzzle => {
			if high {
				0.75
			} else {
				0.60
			}
		}
		Phase::Flight | Phase::Wake => {
			if high {
				2. * 0.05
			} else {
				0.20
			}
		}
		Phase::Contact => 0.40,
	};
	[size, if high { 1. } else { 0. }, 0.]
}

fn colour(stream: Option<&Stream>, hand: Option<Frame>, version: u8, pos: Vec3, last: Vec3) -> Vec3 {
	// Match the exact equipped record, never a post-upgrade hand. The
	// stream has already filtered PAL type 2c and texture 43 or 44.
	stream
		.filter(|_| hand.is_some_and(|f| family(f.base) && f.version == version))
		.map_or(last, |s| s.hue_or(pos, last))
}

struct Bore {
	origin: Vec3,
	offset: u32,
	fired: bool,
}

// PAL updates write both world vectors, pass one to the constructor,
// flip a gp-relative bit and queue the draw. Decode the relocated load,
// its paired stores and the cooldown write. Never alternate by frame ID.
fn bore(ram: &[u8], gp: u32, f: Frame) -> Option<Bore> {
	let vars = u32_at(ram, f.hand + 0x68)? & 0x01ff_ffff;
	let update = u32_at(ram, f.hand + 0x64)? & 0x01ff_ffff;
	if vars < 0x100000 || update < 0x100000 {
		return None;
	}
	// 3a6140 -> 3a67b0 or 326cb8 -> 327200 in the 0237 overlay.
	let (delta, load, clear, set, store, one) = if f.version >= 5 {
		(0x548, 0x8f83, 0x1c, 0x2c, 0x40, 0xaf94)
	} else {
		(0x670, 0x8f82, 0x4c, 0x8c, 0xa0, 0xaf95)
	};
	let pc = update + delta;
	let bit = u32_at(ram, pc)?;
	let lo = bit & 65535;
	if bit >> 16 != load
		|| u32_at(ram, pc + clear)? != (0xaf80_0000 | lo)
		|| u32_at(ram, pc + set)? != ((one << 16) | lo)
	{
		return None;
	}
	let offset = match u32_at(ram, gp.wrapping_add_signed(lo as i16 as i32))? {
		1 => 0x10,
		0 => 0x20,
		_ => return None,
	};
	let origin = scatter::vec3(ram, vars + offset)?;
	if dist2(origin, mob::position(ram, f.hand)?) > 6.25 {
		return None;
	}
	let hi = u32_at(ram, pc + store - 4)?;
	let sw = u32_at(ram, pc + store)?;
	let value = u32_at(ram, pc + set + 4)?;
	if hi >> 16 != 0x3c01 || sw >> 16 != 0xac22 || value >> 16 != 0x2402 {
		return None;
	}
	let addr = (hi << 16).wrapping_add_signed(sw as i16 as i32);
	let fired = u32_at(ram, addr)? == (value & 65535);
	Some(Bore { origin, offset, fired })
}

// State 1 is the contact latch. Hurricane can also reflect from a surface
// without entering state 1. Its per-round +3c counter advances on reflection.
// Never turn a range expiry, a slot recycle or a missed field into a hit.
fn contact(ram: &[u8], t: &mut Track, launch: bool) -> Option<(bool, bool)> {
	let (rec, vars, class) = t.key;
	let state = *ram.get((rec + mob::SLOT) as usize)?;
	if state > 1 {
		return None;
	}
	let rebounds = if class == 0x1881 { u32_at(ram, vars + 0x3c)? } else { 0 };
	let old = t.storm_sample.replace((state, rebounds));
	let bounced = old.map_or(launch && rebounds > 0, |(_, n)| rebounds > n);
	let hit = state == 1 && old.is_none_or(|(s, _)| s == 0);
	Some((state == 0, bounced || hit))
}

// 1881 draw (38b910) looks up its allocation by owner class and slot,
// then indexes a 16-pointer table. The slot on the round is not the bore.
// Validate the relocated lookup before interpreting any pool address.
fn history(ram: &[u8], t: &Track) -> Option<(u32, usize)> {
	let (rec, vars, class) = t.key;
	if class != 0x1881 {
		return None;
	}
	let update = u32_at(ram, rec + 0x64)? & 0x01ff_ffff;
	let call = u32_at(ram, update + 0xa3c)?;
	if call >> 26 != 3 {
		return None;
	}
	let lookup = (call << 2) & 0x01ff_ffff;
	let stride = u32_at(ram, lookup)?;
	let hi = u32_at(ram, lookup + 4)?;
	let lo = u32_at(ram, lookup + 12)?;
	if stride >> 16 != 0x3402 || hi >> 16 != 0x3c03 || lo >> 16 != 0x2466 || u32_at(ram, lookup + 28)? != 0x24c2_0020
	{
		return None;
	}
	let table = (hi << 16).wrapping_add_signed(lo as i16 as i32);
	let owner = table.checked_add(u32_at(ram, vars + 0x14)?.checked_mul(stride & 65535)?)?;
	let lane = u32_at(ram, vars)?;
	if !(0x100000..0x01ff_ff80).contains(&owner) || lane >= 16 || u32_at(ram, owner + 4)? != u32_at(ram, vars + 0x18)?
	{
		return None;
	}
	let buf = u32_at(ram, owner + 0x20 + 4 * lane)? & 0x01ff_ffff;
	let count = u32_at(ram, vars + 0x10)?;
	if !(2..=40).contains(&count) || !(0x100000..0x01ff_fd80).contains(&buf) || buf % 16 != 0 {
		return None;
	}
	Some((buf, count.min(20) as usize))
}

// 38ba88..38bb48 limits the live path to 20 samples. The draw stops
// inserting at state 1 and fades the whole strip with vars+34 / 5.
fn wake(ram: &[u8], t: &Track, moving: bool, out: &mut Vec<WfxPoint>) -> Option<usize> {
	let (buf, n) = history(ram, t)?;
	let gain = if moving {
		1.
	} else {
		(u32_at(ram, t.key.1 + 0x34)? as f32 / 5.).min(1.)
	};
	let mut path = [([0.; 3], 0., 0.); 20];
	let mut total = 0.;
	for j in 0..n {
		let a = buf + 16 * j as u32;
		let pos = scatter::vec3(ram, a)?;
		let radius = f32::from_bits(u32_at(ram, a + 12)?);
		if radius.to_bits() != 0.05f32.to_bits() {
			return None;
		}
		if j == 0 {
			// The draw stops inserting on contact. Its newest point can
			// then be one step behind, even during the recorded fade.
			if dist2(pos, t.pos) > if moving { 0.0004 } else { 16. } {
				return None;
			}
		} else {
			let step = dist2(pos, path[j - 1].0);
			if step > 16. {
				return None;
			}
			total += step.sqrt();
		}
		path[j] = (pos, radius, total);
	}
	if total <= 0. {
		return None;
	}
	let before = out.len();
	for j in 1..n {
		let (pos, r, head) = path[j - 1];
		let (from, _, tail) = path[j];
		if head == tail {
			continue;
		}
		let mut p = point(WAKE, t.id.wrapping_mul(32) + j as u32, pos);
		p.to = Some(from);
		p.rgb = Some(t.dye.map(|v| v * gain));
		p.normal = Some([2. * r, 1. - tail / total, 1. - head / total]);
		out.push(p);
	}
	Some(out.len() - before)
}

impl Events {
	// After the particle walk, before finish publishes the field. This also
	// sees already-owned shots that survive switching to another weapon.
	pub(crate) fn storm_field(&mut self, ram: &[u8], gp: u32, stream: Option<&Stream>) {
		if !self.active {
			return;
		}
		let held = self.last.filter(|f| family(f.base));
		let mut launch = None;
		if let Some(f) = held {
			let debit = self.points.iter().any(|p| p.tag == f.index);
			// The common tip is an estimate. Don't use it for either bore.
			self.points.retain(|p| p.tag != f.index);
			// The game counts the timer only while fire is held (398ca8 + 5d8): let go right after a shot it stays at its start
			// value, and that is no further shot. Take the field in which it was set.
			let b = bore(ram, gp, f);
			let before = self.storm_timer.take().filter(|(k, _)| k.checked_add(1) == Some(f.field)).map(|(_, full)| full);
			self.storm_timer = b.as_ref().map(|b| (f.field, b.fired));
			let edge = !crate::fx_carriers::on() || before == Some(false);
			if let Some(b) = b.filter(|b| b.fired && edge || debit) {
				let mut p = point(f.index, f.field as u32, b.origin);
				// Both PAL muzzle variants use packed 3f204090.
				let amber = [1., 64. / 144., 32. / 144.];
				p.rgb = Some(colour(stream, held, f.version, p.pos, amber));
				p.normal = Some(optics(f.version, Phase::Muzzle));
				if let Some(view) = &mut self.view {
					view.tip = b.origin;
					view.firing = true;
				}
				if hits::log() {
					eprintln!(
						"[wfx storm muzzle] field {} V{} bore +{:x} pos {:?} rgb {:?}",
						f.field, f.version, b.offset, p.pos, p.rgb
					);
				}
				launch = Some((f.version, b.origin));
				self.points.push(p);
			} else if debit && hits::log() {
				eprintln!("[wfx storm muzzle] field {} V{} missing bore", f.field, f.version);
			}
		}
		for t in self
			.tracks
			.previous
			.iter_mut()
			.filter(|t| matches!(t.key.2, 0x1851 | 0x1881))
		{
			let tag = 32 + t.index;
			let Some(i) = self.points.iter().position(|p| p.tag == tag && p.id == t.id) else {
				continue;
			};
			let first = t.prior.is_none();
			let start = launch
				.filter(|(v, _)| *v == t.version && first)
				.map(|(_, pos)| pos)
				.filter(|pos| dist2(*pos, t.pos) <= 9.);
			let Some((moving, hit)) = contact(ram, t, start.is_some()) else {
				self.points.remove(i);
				continue;
			};
			let fallback = if first { tint(BASE).glow } else { t.dye };
			t.dye = colour(stream, self.last, t.version, t.pos, fallback);
			let from = t.prior.or(start).filter(|a| dist2(*a, t.pos) > 0.0004);
			let spans = wake(ram, t, moving, &mut self.points).unwrap_or(0);
			// A bounce has a contact accent in place of its flight head.
			// One light and one hot centre even when the actor lives on.
			if moving && !hit {
				let p = &mut self.points[i];
				p.to = from;
				let mut size = optics(t.version, Phase::Flight);
				size[2] = spans as f32;
				p.normal = Some(size);
				p.rgb = Some(t.dye);
			} else {
				self.points.remove(i);
			}
			if hit {
				let mut p = point(hits::TAG + t.index, t.id, t.pos);
				let mut size = optics(t.version, Phase::Contact);
				if spans == 0 {
					p.to = from;
					size[2] = optics(t.version, Phase::Flight)[0];
				}
				p.normal = Some(size);
				p.rgb = Some(t.dye);
				self.points.push(p);
			}
			if hits::log() {
				eprintln!(
					"[wfx storm] rec {:08x} class {:04x} id {} V{} pos {:?} from {:?} sample {:?} hit {} spans {spans} rgb {:?}",
					t.key.0, t.key.2, t.id, t.version, t.pos, from, t.storm_sample, hit, t.dye
				);
			}
		}
	}
}
