//! RAC_TEXCENSUS: R&C3's half of the engine's picture list (`texcensus.rs`): the plain world as decoded, and the classes of the level's
//! moby table with the pictures they wear.
use crate::scene::MobyRec;
use crate::scene_draw::Props;
use crate::world::World;
use rac_engine::texcensus::{self, Body};
use rac_formats::mesh::Mesh;
use std::collections::BTreeMap;

pub(crate) fn world(w: &World) {
	// Floors: steeper than about 45 degrees is a wall.
	let floors: Vec<_> = w.coll.iter().flat_map(|c| &c.tris).filter(|t| t.n[2] > 0.7).map(|t| t.v).collect();
	texcensus::floors(&floors);
	let parts: [(&str, Vec<&Mesh>); 3] = [
		("ground", w.terrain.iter().collect()),
		("building", w.ties.iter().map(|t| &t.lods[0]).collect()),
		("shrub", w.shrubs.iter().map(|s| &s.mesh).collect()),
	];
	texcensus::world(w.level, w.chunk, parts, &w.textures, w.sky.as_ref(), rac_engine::texpack::repl::peek_thread_repl());
}

/// Every field; the list is written once the asked field is there and nothing waits for a picture any more (at most 400 fields later).
pub(crate) fn objects(field: u64, p: &Props, list: &[MobyRec]) {
	let Some(&(_, at)) = rac_formats::census::ask() else { return };
	if field < at || (p.waits() && field < at + 400) {
		return;
	}
	let mut by: BTreeMap<u32, (usize, &MobyRec)> = BTreeMap::new();
	for m in list {
		by.entry(m.class).or_insert((0, m)).0 += 1;
	}
	let mut bodies = Vec::new();
	for (&unit, &(count, m)) in &by {
		let near = crate::studio::alias(unit);
		let fine = p.decoded.contains_key(&near);
		let Some(c) = p.decoded.get(if fine { &near } else { &unit }) else {
			eprintln!("texcensus: class {:x} (unit {unit:#x}, {count} pieces) has no native body", m.retail_id);
			continue;
		};
		let u = c.mesh.uvs.first().map_or(0., |v| v[0]);
		let kind = if c.mesh.name.starts_with("costume/") || c.mesh.name.starts_with("studio/") {
			"suit"
		} else if crate::addrs_moby::BOOT_DATA.contains(&crate::moby_parts::split(unit).0) {
			"weapon or gadget"
		} else if (1105.0..1775.0).contains(&u) {
			"figure"
		} else if c.joints > 1 {
			"moving object"
		} else {
			"object"
		};
		let form = if fine { "new body" } else if (900.0..1105.0).contains(&u) { "refined body" } else { "game body" };
		bodies.push(Body { kind, name: format!("class {:x} {form}", m.retail_id), mesh: &c.mesh, scale: rac_engine::prop::Prop::placement_scale(m.scale, c), count, at: m.pos });
	}
	eprintln!("texcensus: field {field}: {} classes, {} records", bodies.len(), list.len());
	texcensus::finish(&bodies, &p.tex);
}
