//! [R3W14] The metal (chrome) faces of the moby classes in the native picture.
//!
//! A class keeps its chrome faces apart from its textured ones (`MobyClass::metal`: the Gadgetron vendor's sphere, parts of the
//! hero and of weapons). The engine draws them with an environment map (`Gpu::load_metal`); the map is the GS texture whose TEX0
//! the game writes into the classes' metal packets at load, as on R&C2 (R&C2 scene.rs `metal_tex0`, host/frame.rs `Stage::metal`).
//! A level has TWO maps (R&C1's chrome and glass): the first word seen is the engine's first metal texture, the second distinct one
//! its second, and a class's faces go by the word in their own packet (`scan` before each decode, formats rc2/mobies.rs
//! `set_second_env`). Until all-level build 8 one map (the word noted last) drew every class: on level 12 the ship's hull, whose
//! packets name the 64 x 64 map, drew with the 128 x 128 chrome map and came out white [C: runs t7n_12 / t7g_12, field 2462].
//! Until build exe25 the R&C3 pack never loaded them: the faces were missing and what was left of such a class looked black
//! (the sphere over the vendor crate on levels 10, 11, 13, 21, 22).
//! Game thread: `note` at each class decode. Window thread: `Metal::field` each redraw.

use rac_engine::gsfull::texreq;
use rac_engine::viewer::Gpu;
use rac_formats::level::{Texture, CHROME_KEY, GLASS_KEY};
use rac_formats::mobies::{MetalPacket, MobyClass};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// The environment maps' TEX0 words in the order the level's classes named them (0: none yet), and the last word beyond those two.
static ENV: [AtomicU64; 3] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];

/// The map's texels in VRAM can change every few fields (the texture ring, scene.rs `Reader::field`): a new version of the same
/// word is given to the engine at most once in this many fields (a load uploads every metal packet again).
const REFRESH: u64 = 120;

/// A new level: its classes name other maps.
pub fn level_reset() {
	ENV.iter().for_each(|e| e.store(0, Ordering::Relaxed));
	rac_formats::rc2::mobies::set_second_env(0);
}

/// Before the class at `hdr` is decoded from RAM: the TEX0 words in its metal packets are the level's environment maps. The second
/// distinct word of a level is told to the decoder, so this class's faces under it get the second metal texture.
pub fn scan(ram: &[u8], hdr: u32) {
	for t in env_tex0s(ram, hdr) {
		match place(&[ENV[0].load(Ordering::Relaxed), ENV[1].load(Ordering::Relaxed)], t) {
			Place::Known => {}
			Place::New(i) => {
				ENV[i].store(t, Ordering::Relaxed);
				if i == 1 {
					rac_formats::rc2::mobies::set_second_env(t);
				}
				eprintln!("rac3: native: metal environment map {} TEX0 {t:#x} (class {hdr:#x})", i + 1);
			}
			Place::Beyond => {
				if ENV[2].swap(t, Ordering::Relaxed) != t {
					eprintln!("rac3: native: metal: a third environment map TEX0 {t:#x} (class {hdr:#x}) draws with the first");
				}
			}
		}
	}
}

#[derive(Debug, PartialEq)]
enum Place {
	Known,
	New(usize),
	Beyond,
}

/// Where the word `t` goes among the level's two maps so far (0 = free).
fn place(maps: &[u64; 2], t: u64) -> Place {
	match maps.iter().position(|&m| m == t || m == 0) {
		Some(i) if maps[i] == t => Place::Known,
		Some(i) => Place::New(i),
		None => Place::Beyond,
	}
}

fn r32(ram: &[u8], a: u32) -> u32 {
	ram.get(a as usize..a as usize + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The distinct GS TEX0 words in the A+D data of a RAM class's metal packets, in packet order (header +6 count, +7 first index of
/// the packet table at +0; each entry: list address, quadword count). A slot the game has not written yet (the file's slot number,
/// high word all ones) is no word.
fn env_tex0s(ram: &[u8], hdr: u32) -> Vec<u64> {
	let mut out = Vec::new();
	let table = r32(ram, hdr) & 0x01ff_ffff;
	let (count, first) = (r32(ram, hdr + 4) >> 16 & 0xff, r32(ram, hdr + 4) >> 24);
	for k in 0..count {
		let e = table + (first + k) * 16;
		let (list, qw) = (r32(ram, e) & 0x01ff_ffff, r32(ram, e + 4) & 0xffff);
		let (mut a, end) = (list, list + qw * 16);
		while a < end && (a as usize) < ram.len() {
			let c = r32(ram, a);
			let cmd = (c >> 24) & 0x7f;
			if cmd & 0x60 != 0x60 {
				a += 4;
				continue;
			}
			let (vn, vl) = ((cmd >> 2) & 3, cmd & 3);
			let n = match (c >> 16) & 0xff {
				0 => 256,
				n => n,
			};
			let bytes = ([4, 2, 1, 0][vl as usize] * (vn + 1) * n + 3) & !3;
			if cmd & 0xf == 0xc {
				for q in (0..bytes).step_by(16) {
					let at = a + 4 + q;
					let t = r32(ram, at) as u64 | (r32(ram, at + 4) as u64) << 32;
					if r32(ram, at + 8) & 0xff == 6 && t >> 32 != 0xffff_ffff && !out.contains(&t) {
						out.push(t);
					}
				}
			}
			a += 4 + bytes;
		}
	}
	out
}

/// What the engine's metal draw was given last.
#[derive(Default)]
pub struct Metal {
	/// The two maps' TEX0 words and texreq versions (one map on the level: twice the same; version 0: not read yet).
	given: Option<[(u64, u32); 2]>,
	/// `keys` of the classes with metal packets.
	keys: Vec<u32>,
	/// The field of the last load.
	at: u64,
	/// Given without the gloss on glass (glass_gloss.rs)?
	bare: bool,
}

impl Metal {
	/// Loads the metal packets of `decoded` (class header -> class) with the environment maps: at the first read of the first map,
	/// when the maps or the classes with metal packets change, and for new texels of a map (`REFRESH`). Until the second map is
	/// read its faces draw with the first.
	pub fn field(&mut self, g: &mut Gpu, decoded: &HashMap<u32, Arc<MobyClass>>, pages: &rac_engine::viewer::gpu::plan64::Images, field: u64) {
		let a = ENV[0].load(Ordering::Relaxed);
		if a == 0 {
			return;
		}
		let b = match ENV[1].load(Ordering::Relaxed) {
			0 => a,
			b => b,
		};
		for t in [a, b] {
			if !texreq::is_held(t) {
				texreq::want(t);
			}
		}
		let Some((ta, va)) = texreq::get_versioned(a) else { return };
		let (tb, vb) = match texreq::get_versioned(b) {
			Some(x) if b != a => x,
			_ => (ta.clone(), if b == a { va } else { 0 }),
		};
		let now = [(a, va), (b, vb)];
		let keys = keys(decoded.iter().filter(|(_, c)| !c.metal.is_empty()).map(|(&id, c)| (id, &c.metal[..])));
		let bare = crate::glass_gloss::off();
		if keys.is_empty() || !due(self.given, now, keys == self.keys && bare == self.bare, field.saturating_sub(self.at)) {
			return;
		}
		if self.given.map(|x| [x[0].0, x[1].0]) != Some([a, b]) {
			eprintln!("rac3: native: metal: {} classes, environment maps {}x{} (TEX0 {a:#x}) and {}x{} (TEX0 {b:#x})", keys.len() / 2, ta.w, ta.h, tb.w, tb.h);
		}
        if rac_engine::devtune::f32("metal_reuse",0.)>0.5 {
            g.renew_metal(decoded,[&ta,&tb],|key|bare && crate::glass_gloss::see_through(pages,key),crate::glass_gloss::by_pages);
        } else {
		let tex = |t: &Texture| Texture { w: t.w, h: t.h, rgba: t.rgba.clone() };
		let packets = decoded.iter().filter(|(_, c)| !c.metal.is_empty()).filter_map(|(&id, c)| Some((id, crate::glass_gloss::packets(c, pages)?))).collect();
		g.load_metal(packets, &HashMap::from([(CHROME_KEY, tex(&ta)), (GLASS_KEY, tex(&tb))]));
        }
		(self.given, self.keys, self.at, self.bare) = (Some(now), keys, field, bare);
	}
}

/// Is a load due? `now` = the maps' (TEX0, version), `same_classes` = the classes with metal packets are the given ones,
/// `since` = fields since the last load.
fn due(given: Option<[(u64, u32); 2]>, now: [(u64, u32); 2], same_classes: bool, since: u64) -> bool {
	match given {
		Some(g) if g[0].0 == now[0].0 && g[1].0 == now[1].0 => !same_classes || ((g[0].1 != now[0].1 || g[1].1 != now[1].1) && since >= REFRESH),
		_ => true,
	}
}

/// The classes' change key: per class (sorted by id) its id and a fingerprint of its metal packets (the held weapon's class
/// address is the same for every weapon; R&C2 host/frame/metal_env.rs `keys`).
fn keys<'a>(classes: impl Iterator<Item = (u32, &'a [MetalPacket])>) -> Vec<u32> {
	let mut v: Vec<(u32, u32)> = classes.map(|(id, p)| (id, fingerprint(p))).collect();
	v.sort_unstable();
	v.into_iter().flat_map(|(id, f)| [id, f]).collect()
}

fn fingerprint(packets: &[MetalPacket]) -> u32 {
	let mix = |h: u32, x: u32| (h ^ x).wrapping_mul(0x0100_0193);
	let mut h = mix(0x811c_9dc5, packets.len() as u32);
	for p in packets {
		h = mix(mix(mix(h, p.positions.len() as u32), p.faces.len() as u32), p.skin.len() as u32);
		let n = p.positions.len();
		for i in [0, n / 3, n / 2, n.saturating_sub(1)].into_iter().filter(|&i| i < n) {
			h = p.positions[i].iter().fold(h, |h, x| mix(h, x.to_bits()));
		}
	}
	h
}

#[cfg(test)]
mod tests {
	use super::*;

	const T: u64 = 0x8005_8305_ddb0_8b00;

	/// A class header at 0x100 with one metal packet (table entry 2) whose list holds an unpack of two A+D rows, the second TEX0.
	#[test]
	fn the_first_tex0_of_the_metal_packets() {
		let mut ram = vec![0u8; 0x1000];
		let mut w = |a: usize, x: u32| ram[a..a + 4].copy_from_slice(&x.to_le_bytes());
		w(0x100, 0x200);
		w(0x104, 2 << 24 | 1 << 16);
		w(0x200 + 2 * 16, 0x400);
		w(0x200 + 2 * 16 + 4, 3);
		w(0x400, 0x0100_0404); // STCYCL
		w(0x404, 0x6c02_0000); // UNPACK V4-32, 2 rows
		w(0x408 + 8, 0x42);
		w(0x418, T as u32);
		w(0x41c, (T >> 32) as u32);
		w(0x420, 6);
		assert_eq!(env_tex0s(&ram, 0x100), [T]);
		ram[0x420] = 8;
		assert!(env_tex0s(&ram, 0x100).is_empty());
		// A slot the game has not written yet is no word.
		ram[0x420] = 6;
		ram[0x41c..0x420].copy_from_slice(&[0xff; 4]);
		assert!(env_tex0s(&ram, 0x100).is_empty());
	}

	/// Level 12: the first word a class names is map 1, the next other word map 2, a further one has no place.
	#[test]
	fn the_maps_take_their_places_in_the_order_seen() {
		assert_eq!(place(&[0, 0], T), Place::New(0));
		assert_eq!(place(&[T, 0], T), Place::Known);
		assert_eq!(place(&[T, 0], T + 1), Place::New(1));
		assert_eq!(place(&[T, T + 1], T + 1), Place::Known);
		assert_eq!(place(&[T, T + 1], T + 2), Place::Beyond);
	}

	#[test]
	fn a_load_is_due_for_a_new_map_new_classes_or_aged_texels() {
		let m = |a: (u64, u32), b: (u64, u32)| [a, b];
		assert!(due(None, m((T, 1), (T, 1)), true, 0));
		assert!(!due(Some(m((T, 1), (T, 1))), m((T, 1), (T, 1)), true, 10_000));
		assert!(due(Some(m((T, 1), (T, 1))), m((T, 1), (T, 1)), false, 0), "another class set");
		assert!(!due(Some(m((T, 1), (T, 1))), m((T, 2), (T, 2)), true, REFRESH - 1), "new texels too soon");
		assert!(due(Some(m((T, 1), (T, 1))), m((T, 2), (T, 2)), true, REFRESH));
		assert!(due(Some(m((T, 1), (T, 1))), m((T, 1), (T + 1, 0)), true, 0), "a second map");
		assert!(due(Some(m((T, 1), (T + 1, 0))), m((T, 1), (T + 1, 3)), true, REFRESH), "the second map's texels were read");
	}

	#[test]
	fn same_id_other_metal_packets_change_the_key() {
		let pk = |n: usize, x: f32| MetalPacket { positions: (0..n).map(|i| [x + i as f32, 0.0, 1.0]).collect(), faces: vec![(-3, [0, 1, 2])], ..Default::default() };
		let (a, b) = (vec![pk(6, 0.0), pk(4, 1.0)], vec![pk(5, 0.0), pk(4, 1.0)]);
		let key = |p: &Vec<MetalPacket>| keys([(7u32, &p[..])].into_iter());
		assert_ne!(key(&a), key(&b));
		assert_eq!(key(&a), key(&a.clone()));
		assert_ne!(key(&a), keys([(8u32, &a[..])].into_iter()));
	}
}
