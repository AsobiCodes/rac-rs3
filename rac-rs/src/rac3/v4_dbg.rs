//! [b24 V4] Find-out switch, default off: `RC3_AIR_SET=17=0,2=0.5` overrides `planet_fog::air` for those levels.

/// The overridden open-air haze of `level`, if `RC3_AIR_SET` names it.
pub fn air_override(level: usize) -> Option<f32> {
	static SET: std::sync::OnceLock<Vec<(usize, f32)>> = std::sync::OnceLock::new();
	let set = SET.get_or_init(|| {
		let v = std::env::var("RC3_AIR_SET").unwrap_or_default();
		v.split(',').filter_map(|p| p.split_once('=').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)))).collect()
	});
	set.iter().find(|x| x.0 == level).map(|x| x.1)
}
