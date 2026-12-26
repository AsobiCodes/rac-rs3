#[test]
#[ignore = "private PAL level census"]
fn surface62() {
	let iso = std::env::var("RC3_ISO").unwrap();
	let (l, _) = rac_formats::rc3::level::load_level_image(&iso, 19).unwrap();
	let w = crate::world::World::from_level(&l, None).unwrap();
	for (x, y, z) in [(330.68, 417.43, 107.), (431.62, 253.4, 101.)] {
		let mut hits = std::collections::BTreeMap::new();
		for (i, m) in w.terrain.iter().chain(w.ties.iter().map(|t| &t.lods[0])).enumerate() {
			for &(tex, f) in &m.faces {
				for j in f.map(|v| v as usize) {
					let p = m.positions[j];
					if (p[0] - x).hypot(p[1] - y) > 8. || (p[2] - z).abs() > 4. {
						continue;
					}
					let k = tex & rac_formats::mobies::KEY_MASK;
					let avg = w
						.textures
						.get(&k)
						.map(|t| std::array::from_fn::<_, 4, _>(|i| t.rgba.iter().map(|p| p[i] as usize).sum::<usize>() / t.rgba.len()));
					hits.entry((i < w.terrain.len(), tex))
						.or_insert_with(Vec::new)
						.push((p, m.colours.get(j), avg, m.uvs.get(j)));
				}
			}
		}
		for (k, v) in hits {
			println!("near {x} {k:x?} {} {:.1?}", v.len(), v[0]);
		}
	}
}
