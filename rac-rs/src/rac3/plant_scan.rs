//! `--plant-scan ISO MAPS OUTDIR`: where every new plant stands over the ground, beside the disc's own plant of that place, without a window or
//! a game. Writes one table a map (`mN_C.plants`): id, layer, mesh, piece, place, height, up, smallest and largest distance of the foot,
//! slope, metres it goes down, the disc's piece, how much higher our lowest point is than the disc's.
pub fn scan(iso: &str, maps: &str, out: &str) {
	for id in maps.split(',').filter_map(|m| m.trim().parse::<usize>().ok()) {
		let Ok((l, raw)) = rac_formats::rc3::level::load_level_image(iso, id) else { eprintln!("plant scan: no level {id}"); continue };
		let n = rac_formats::rc2::level::chunk_blocks(&raw).map_or(1, |b| b.len().max(1));
		let lights = rac_formats::rc2::gameplay::lights(&l.gameplay).unwrap_or_default();
		let ties = crate::tiecol::placed(&l, &lights).map(|t| t.0).unwrap_or_default();
		let shrubs = rac_formats::shrubs::lit_instances(&l, &lights).unwrap_or_default();
		for chunk in 0..n {
			let table = rac_engine::viewer::gpu::p5::own::table(id, chunk);
			let disc = |p: usize| {
				let m = match table.get(p).copied().flatten()? { (1, i) => &ties.get(i)?.lods[0], (2, i) => &shrubs.get(i)?.mesh, _ => return None };
				Some((m.name.replace(char::is_whitespace, "_"), m.positions.iter().map(|p| p[2]).fold(f32::MAX, f32::min)))
			};
			let Some(lines) = rac_engine::viewer::studio::plants(id, chunk, &disc) else { eprintln!("plant scan: map {id}.{chunk}: no scenery"); continue };
			let _ = std::fs::write(format!("{out}/m{id}_{chunk}.plants"), lines.join("\n") + "\n");
		}
	}
}
