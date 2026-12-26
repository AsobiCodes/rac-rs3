// Emissive pools without a rocky crust. Work in world units, with the original
// illumination and hue under the moving film. Attenuate detail before aliasing.
fn hot_surface(p: vec3<f32>, view: vec3<f32>, fp: f32, uv0: vec2<f32>, slot: u32, metal: bool) -> vec3<f32> {
	let t = w.eye.w * select(1.0, 0.38, metal);
	let q = p.xy * select(0.52, 0.33, metal);
	let a = lnoise_d(q + t * vec2<f32>(0.33, -0.22));
	let b = lnoise_d(q * 2.3 + t * vec2<f32>(-0.18, 0.38) + a.yz * 0.16);
	let detail = 1.0 - smoothstep(0.06, 0.36, fp);
	let slope = (a.yz * 0.12 + b.yz * (0.055 * detail)) * (1.0 - smoothstep(0.3, 1.2, fp));
	let n = normalize(vec3<f32>(-slope, 1.0));
	// No sampling across a foreground silhouette, a gap or another pool.
	let uv = project(p + vec3<f32>(slope * 0.25, 0.0)).xy;
	var sample_uv = uv0;
	if (all(uv >= vec2<f32>(0.0)) && all(uv < vec2<f32>(1.0))) {
		let hit = wpos_at(vec2<i32>(uv * w.size.xy));
		if (pic_ok(uv) && (u32(hit.a - 0.5) & 63u) == slot && abs(hit.z - p.z) < 0.15) {
			sample_uv = uv;
		}
	}
	let base = to_linear(textureSampleLevel(scene, lsamp, sample_uv, 0.0).rgb);
	let pulse = sin(dot(q, vec2<f32>(0.73, 1.17)) + 3.0 * a.x - t * 1.9);
	if (metal) {
		// Slow viscous rolls and a broad reflection of the key on polished crests.
		let key = select(vec3<f32>(0.36, -0.48, 0.8), w.sun.xyz, w.sun.w > 0.0);
		let h = normalize(view + key + vec3<f32>(0.0, 0.0, 0.0001));
		let gloss = pow(max(dot(n, h), 0.0), 42.0);
		let edge = pow(1.0 - clamp(dot(view, n), 0.0, 1.0), 4.0);
		return base * (0.98 + 0.09 * pulse + 0.22 * dot(slope, key.xy))
			+ mix(base, vec3<f32>(luma(base)), 0.45) * (0.55 * gloss + 0.18 * edge);
	}
	// Plasma filaments advect with the broad field. Widen them at distance
	// before fading to the original floor, keeping the game's energy colour.
	let band = abs(a.x + (b.x - 0.5) * 0.38 + pulse * 0.14 - 0.5);
	let filament = (1.0 - smoothstep(0.01, 0.075 + min(fp, 0.2) * 0.5, band)) * detail;
	return base * (0.95 + 0.08 * pulse + 0.35 * filament) + vec3<f32>(luma(base) * 0.09 * filament);
}
