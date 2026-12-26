//! [PC] The glass of the pilot's helmet. On the PS2 the helmet (one body, `studio::HELMET`; 58 of its 852 faces) carries a clear pane, drawn with the
//! half-open part of its own page. Our helmet's page keeps something else in that channel, so the pane is a body of its own here, fitted to our
//! helmet's opening. It is worn exactly where and when our helmet is drawn, with the same joints and the same fade: whatever the game does with
//! the helmet (off, another head piece, a film) it does with the glass. The PS2 helmet, drawn from far away, keeps its own.
//! The pane's file is built in; `visor/7f5747e8bea34c02.pane` in the folder of the material library takes its place. RAC_TUNE helmet_glass=0: none.
use crate::scene::MobyRec;
use rac_engine::viewer::studio::visor;
use rac_formats::level::Texture;
use rac_formats::mobies::MobyClass;
use std::collections::HashMap;
use std::sync::OnceLock;

const FILE: &str = "visor/7f5747e8bea34c02.pane";
/// Free in the keys of whole bodies (moby_parts.rs: a class address is below 0x0200_0000; `studio::alias` is the bit below).
const GLASS: u32 = 0x0400_0000;
/// The Infernox has a helmet of its own (prop_frame.rs).
const OWN_HELMET: u32 = 4;

type Point = [f32; 8];

struct Pane {
	across: usize,
	points: Vec<Point>,
}

fn read(b: &[u8]) -> Option<Pane> {
	let b = b.strip_prefix(b"PANE0001")?;
	let word = |i: usize| b.get(4 * i..4 * i + 4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
	let (along, across) = (word(0)? as usize, word(1)? as usize);
	if !(2..=1024).contains(&along) || !(2..=1024).contains(&across) || b.len() != 8 + 32 * along * across {
		return None;
	}
	let points: Vec<Point> = b[8..].chunks_exact(32).map(|p| std::array::from_fn(|k| f32::from_le_bytes([p[4 * k], p[4 * k + 1], p[4 * k + 2], p[4 * k + 3]]))).collect();
	points.iter().flatten().all(|x| x.is_finite() && x.abs() < 10.).then_some(Pane { across, points })
}

fn pane() -> Option<&'static Pane> {
	static PANE: OnceLock<Option<Pane>> = OnceLock::new();
	PANE.get_or_init(|| {
		let own = visor::file(FILE).and_then(|b| read(&b));
		eprintln!("rac3: helmet glass: {}", if own.is_some() { FILE } else { "built in" });
		own.or_else(|| read(include_bytes!("visor/7f5747e8bea34c02.pane")))
	}).as_ref()
}

pub fn is(unit: u32) -> bool {
	unit & 0x8000_0000 == 0 && unit & GLASS != 0
}

/// The key of the glass for a helmet drawn with our model; None for the parts of a body, whose keys use that bit.
pub fn key(unit: u32) -> Option<u32> {
	(crate::moby_parts::split(unit).1.is_none() && crate::studio::alias(unit) == unit).then_some(unit | GLASS)
}

/// The glass of `helmet` (our model of it, drawn under `unit`).
pub fn make(unit: u32, identity: u64, helmet: &MobyClass, tex: &mut HashMap<u32, Texture>) -> Option<(u32, MobyClass)> {
	if identity != crate::studio::HELMET || !visor::on() {
		return None;
	}
	let (key, p) = (key(unit)?, pane()?);
	let head = *helmet.skin.first()?;
	let mut c = helmet.clone();
	let n = p.points.len();
	c.mesh.name = "helmet glass".into();
	c.mesh.positions = p.points.iter().map(|q| [q[0], q[1], q[2]]).collect();
	c.mesh.normals = p.points.iter().map(|q| [q[3], q[4], q[5]]).collect();
	c.mesh.uvs = p.points.iter().map(|q| [q[6], q[7]]).collect();
	c.mesh.faces = (0..n - p.across).filter(|i| (i + 1) % p.across != 0).flat_map(|i| {
		let (a, b, d, e) = (i as u32, (i + p.across) as u32, (i + 1) as u32, (i + p.across + 1) as u32);
		[(visor::KEY, [a, b, e]), (visor::KEY, [a, e, d])]
	}).collect();
	c.mesh.strip_phase.clear();
	c.mesh.colours.clear();
	c.mesh.lit = None;
	c.normals.clone_from(&c.mesh.normals);
	c.skin = vec![head; n];
	(c.colour_start, c.second_last_start, c.last_start, c.glow) = (n, n, n, 0);
	c.flat.clear();
	c.metal.clear();
	c.shadow_prims.clear();
	c.collision = None;
	tex.entry(visor::KEY).or_insert_with(visor::picture);
	Some((key, c))
}

/// The list with the glass behind every helmet of ours in it; None = there is none.
pub fn wear(list: &[MobyRec], look: Option<u32>, known: impl Fn(u32) -> bool) -> Option<Vec<MobyRec>> {
	let glass = |m: &MobyRec| key(m.class).filter(|&k| !m.additive && known(k));
	if look == Some(OWN_HELMET) || !visor::on() || !list.iter().any(|m| glass(m).is_some()) {
		return None;
	}
	Some(list.iter().flat_map(|m| [Some(m.clone()), glass(m).map(|class| MobyRec { class, metal: None, tint: None, ..m.clone() })]).flatten().collect())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_built_in_pane_is_whole_and_faces_forward() {
		let p = read(include_bytes!("visor/7f5747e8bea34c02.pane")).unwrap();
		let mid = p.points[p.points.len() / 2 + p.across / 2];
		assert!(mid[3] > 0.9 && mid[0] > 0.2, "{mid:?}");
		assert!(p.points.iter().all(|q| q[6] >= 0. && q[6] < 0.3));
		assert!(read(b"PANE0001\0\0").is_none());
	}

	#[test]
	fn only_whole_bodies_with_our_model_have_a_key() {
		assert_eq!(key(0x0123_4560), None);
		let k = key(crate::studio::alias(0x0123_4560)).unwrap();
		assert!(is(k) && !is(0x0323_4560) && !is(crate::moby_parts::key(0x0123_4560, 1)));
	}
}
