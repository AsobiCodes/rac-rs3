// Wind ripples in metres, independent of how each triangle tiles its diffuse
// texture. The long and short wavelengths fade at their own pixel footprint.
fn sand_relief(p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, dist: f32, quality: f32) -> f32 {
	let normal = cross(dx, dy);
	let slope = abs(normal.z) * inverseSqrt(max(1e-18, dot(normal, normal)));
	let close = (1.0 - smoothstep(13.0, 38.0, dist)) * smoothstep(0.55, 0.9, slope);
	if (close < 0.001) { return 1.0; }
	let footprint = max(length(dx.xy), length(dy.xy));
	let fade = close * (1.0 - smoothstep(0.04, 0.14, footprint));
	if (fade < 0.001) { return 1.0; }
	const wind = vec2<f32>(0.87, 0.493);
	const across = vec2<f32>(-0.493, 0.87);
	let q = vec2<f32>(dot(p.xy, wind), dot(p.xy, across));
	let drift = dfx_vnoise(q * vec2<f32>(0.42, 0.63));
	let phase = q.x * 23.0 + drift * 5.2 + sin(q.y * 1.5 + q.x * 0.61) * 0.9;
	// Windward and slip faces have different slopes. Avoid adding a second
	// broad light to the baked ground. Only change the local contrast.
	let fine = 1.0 - smoothstep(0.018, 0.065, footprint);
	let ridge = sin(phase) - 0.34 * fine * cos(phase * 2.0);
	var variation = ridge * (0.024 + 0.038 * drift);
	if (quality >= 2.0 && fine > 0.0) {
		let grains = dfx_vnoise(q * vec2<f32>(31.0, 19.0));
		var flecks = (grains - 0.5) * 0.13;
		if (quality >= 3.0) {
			let v = (u.eye.xyz - p) / max(0.001, dist);
			let mica = dfx_vnoise(p.xy * 59.0);
			let glint = smoothstep(0.84, 0.98, mica) * (1.0 - smoothstep(0.004, 0.015, footprint));
			flecks += glint * (0.12 + 0.21 * abs(dot(v.xy, across)));
		}
		variation += fine * flecks;
	}
	return 1.0 + fade * variation;
}
