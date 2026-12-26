//! `--shape-scan ISO MAPS OUTDIR`: how far the new bodies leave the shape of the disc's pieces they stand for, without a window or a game
//! (engine `studio::shapes`). Writes one table a map (`mN_C.shapes`); start it with RAC_TUNE original_shape=0,film_hull=0, else the pieces
//! that already have the disc's shape are not in it.
use rac_engine::viewer::studio::DiscPiece;
use rac_formats::mesh::Mesh;
type V3 = [f32; 3];
/// Maps with round moons: up is the piece's own axis there, not the world's.
const MOONS: [usize; 2] = [11, 14];

type Wear = (u32, [[f32; 2]; 3]);
fn faces(m: &Mesh) -> (Vec<[V3; 3]>, Vec<Wear>) {
	m.faces.iter().filter_map(|f| {
		let [a, b, c] = f.1.map(|i| m.positions.get(i as usize).copied());
		let uv = f.1.map(|i| m.uvs.get(i as usize).copied().unwrap_or_default());
		Some(([a?, b?, c?], (f.0, uv))).filter(|t| t.0.iter().flatten().all(|v| v.is_finite()))
	}).unzip()
}
/// `plain`: the pictures instead of the shapes (`--plain-scan`, `mN_C.plain`).
pub fn scan(iso: &str, maps: &str, out: &str, plain: bool) {
	for id in maps.split(',').filter_map(|m| m.trim().parse::<usize>().ok()) {
		let Ok((l, raw)) = rac_formats::rc3::level::load_level_image(iso, id) else { eprintln!("shape scan: no level {id}"); continue };
		let blocks = rac_formats::rc2::level::chunk_blocks(&raw).unwrap_or_default();
		let lights = rac_formats::rc2::gameplay::lights(&l.gameplay).unwrap_or_default();
		let ties = crate::tiecol::placed(&l, &lights).map(|t| t.0).unwrap_or_default();
		let places = rac_formats::rc2::gameplay::tie_placements(&l.gameplay).unwrap_or_default();
		let shrubs = rac_formats::shrubs::lit_instances(&l, &lights).unwrap_or_default();
		for chunk in 0..blocks.len().max(1) {
			let began = std::time::Instant::now();
			let terrain = match blocks.get(chunk) { Some(b) if chunk > 0 => rac_formats::rc2::level::terrain_meshes_of(&l, b), _ => rac_formats::rc2::level::terrain_meshes(&l) }.unwrap_or_default();
			let table = rac_engine::viewer::gpu::p5::own::table(id, chunk);
			let disc = |p: usize| {
				let z = [0., 0., 1.];
				let (name, m, up) = match table.get(p).copied().flatten()? {
					(0, i) => (format!("ground_{i}"), terrain.get(i)?, z),
					(1, i) => {
						let m = &ties.get(i)?.lods[0];
						let place = m.name.rsplit('_').next().and_then(|n| places.get(n.parse::<usize>().ok()?));
						let up = place.filter(|_| MOONS.contains(&id)).map_or(z, |p| [p.1[8], p.1[9], p.1[10]]);
						let long = up.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
						(place.map_or_else(|| "tie".to_owned(), |p| format!("tie_{}", p.0)), m, up.map(|v| v / long))
					}
					(2, i) => { let s = shrubs.get(i)?; (format!("shrub_{}", s.class_id), &s.mesh, z) }
					_ => return None,
				};
				let (tris, wear) = faces(m);
				Some(DiscPiece { name, tris, up, wear })
			};
			let floor: Vec<[V3; 3]> = crate::veg::collision_cached(&l, &raw, chunk).map_or_else(Vec::new, |c| c.tris.iter().map(|t| t.v).collect());
			if plain {
				let pictures = l.all_textures().unwrap_or_default();
				let Some(lines) = rac_engine::viewer::studio::plain(id, chunk, &disc, table.len(), &pictures, &floor) else { eprintln!("plain scan: map {id}.{chunk}: no scenery"); continue };
				eprintln!("plain scan: map {id}.{chunk}: {} pieces, {:.0} s", lines.len(), began.elapsed().as_secs_f32());
				let _ = std::fs::write(format!("{out}/m{id}_{chunk}.plain"), lines.join("\n") + "\n");
				continue;
			}
			let Some(lines) = rac_engine::viewer::studio::shapes(id, chunk, &disc, &floor) else { eprintln!("shape scan: map {id}.{chunk}: no scenery"); continue };
			eprintln!("shape scan: map {id}.{chunk}: {} pieces, {:.0} s", lines.len(), began.elapsed().as_secs_f32());
			let _ = std::fs::write(format!("{out}/m{id}_{chunk}.shapes"), lines.join("\n") + "\n");
		}
	}
}
