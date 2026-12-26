// Optical depth through the visible part of a lava plume. Each sample has
// its own world-space density and source radiance. Oblique, sliding noise
// planes use the crust atlas mip chain without another volume allocation.
fn steam_volume(interval: vec2<f32>, direction: vec3<f32>, k: i32, top: f32, height: f32, vote: f32) -> vec4<f32> {
	let extent = u.boxes[2*k];
	let ray_len = length(direction);
	let span = (interval.y - interval.x) * ray_len;
	let nearest = interval.x * ray_len;
	let range_scale = vscale_of(k);
	let fade = 1.0 - smoothstep(FADE_NEAR * range_scale, FAR * range_scale, nearest);
	if (fade <= 0.0) { return vec4<f32>(0.0); }
	let budget = select(4, select(7, 11, u.air2.y > 2.5), u.air2.y > 1.5);
	let count = min(budget, max(2, i32(ceil(span * 3.2))));
	let dt = (interval.y - interval.x) / f32(count);
	let dx = min(span, 7.0 * veil_tall(k)) / f32(count);
	let period = u.eye.w / PERIOD;
	let lod = clamp(log2(max(1.0, span / f32(count))) + 2.0, 2.0, 5.0);
	let trusted_pool = u.boxes[2*k+1].w > 0.5;
	var support = 1.0;
	if (trusted_pool || u.air2.z > 0.5) {
		support = molten(interval, direction, top, height * 0.45);
		if (support <= 0.001) { return vec4<f32>(0.0); }
	}
	var transmittance = 1.0;
	var light = vec3<f32>(0.0);
	for (var j = 0; j < count; j++) {
		let t = interval.x + (f32(j) + 0.5) * dt;
		let p = u.eye.xyz + direction * t;
		let z = max(p.z - top, 0.0);
		let h = z / height;
		let side = min(p.xy - extent.xy, extent.zw - p.xy);
		let rim = smoothstep(0.0, 0.55, min(side.x, side.y));
		let base = p.xy - vec2<f32>(0.22, -0.07) * z;
		let fuel = smoothstep(0.12, 0.86, heat_at(base, 4.0));
		let a = vec2<f32>(dot(p.xy, vec2<f32>(0.73, 0.48)), z + p.y * 0.29);
		let b = vec2<f32>(dot(p.xy, vec2<f32>(-0.37, 0.87)), z - p.x * 0.42);
		let roll = textureSampleLevel(book, samp, a * 0.23 - vec2<f32>(9.0, 49.0) * period, lod).a;
		let curl = textureSampleLevel(book, samp, b * 0.41 + vec2<f32>(0.33, -0.21) * roll - vec2<f32>(-4.0, 88.0) * period, lod).a;
		let plume = smoothstep(0.28, 0.76, 0.60 * roll + 0.40 * curl);
		let sky = air_over(p.xy);
		let open = select(0.0, smoothstep(0.0, 0.8, sky.y), z < sky.x);
		let bank = open * (0.18 + fuel) * (0.24 + 1.65 * plume) * exp(-1.75*h);
		let density = bank * (1.0 - smoothstep(0.56, 1.0, h)) * rim * smoothstep(0.25, 1.2, t * ray_len);
		let opacity = 1.0 - exp(-density * VEIL_DENS * u.air.y * dx * support / veil_tall(k));
		let glow = ramp(0.76 + 0.20*fuel) * (1.4 - 0.55 * h);
		let radiance = mix(glow, vec3<f32>(0.55, 0.49, 0.45), smoothstep(0.12, 0.96, h));
		light += transmittance * opacity * radiance;
		transmittance *= 1.0 - opacity;
	}
	let alpha = 1.0 - transmittance;
	let scale = vote * fade * min(1.0, VEIL_MAX / (range_scale * max(0.0001, alpha)));
	return vec4<f32>(light * scale, alpha * scale);
}
