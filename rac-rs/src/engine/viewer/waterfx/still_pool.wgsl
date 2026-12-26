// Still water in a built basin (`Liquid::ShallowWater`, STILL_SLOT: flows = (tint, -8); opaque: STILL_DEEP_SLOT, w = -9, `deep`).
// The scene copy holds the lit bed itself (the game's own flat layers of this pool are not drawn), so no second bed picture is read.
// pool_art: layers 0..3 = the 16 fields of the light net (four a layer, square root of light / 5), layer 4 = slope xy, height.
@group(0) @binding(17) var pool_art: texture_2d_array<f32>;
const POOL_TILE: f32 = 2.6;
const NET_LOOP: f32 = 6.0;

fn pool_mip(foot: f32) -> f32 { return clamp(log2(max(1.0, 512.0 * foot / POOL_TILE)), 0.0, 9.0); }
fn pool_net(q: vec2<f32>, t: f32, foot: f32) -> f32 {
	let f = fract(t / NET_LOOP) * 16.0;
	let a = i32(floor(f)) % 16;
	let b = (a + 1) % 16;
	let uv = q / POOL_TILE;
	let m = pool_mip(foot);
	let x = textureSampleLevel(pool_art, flow_repeat, uv, a / 4, m)[a % 4];
	let y = textureSampleLevel(pool_art, flow_repeat, uv, b / 4, m)[b % 4];
	return 5.0 * mix(x * x, y * y, fract(f));
}
fn pool_slope(q: vec2<f32>, t: f32, foot: f32) -> vec2<f32> {
	let m = pool_mip(foot);
	let a = textureSampleLevel(pool_art, flow_repeat, q / POOL_TILE + t * vec2<f32>(0.021, 0.013), 4, m).xy - 0.5;
	let r = vec2<f32>(q.x * 0.80 - q.y * 0.60, q.x * 0.60 + q.y * 0.80) * 0.57;
	let b = textureSampleLevel(pool_art, flow_repeat, r / POOL_TILE - t * vec2<f32>(0.012, 0.019), 4, max(m - 0.8, 0.0)).xy - 0.5;
	return a * 0.075 + vec2<f32>(b.x * 0.80 + b.y * 0.60, -b.x * 0.60 + b.y * 0.80) * 0.095;
}
fn pool_bed(eye: vec3<f32>, p: vec3<f32>, zw: f32, uv: vec2<f32>) -> vec3<f32> {
	// (Only near the pixel's own ray: the point on the ray through `p` at the depth read at uv.)
	return eye + (p - eye) * max(scene_z(uv) / zw, 1.0);
}

// Single bubbles, `f` cells a metre, `dens` = the share of cells with one: a thin rim, faint inside; their mean where a pixel is wider.
fn pool_bubbles(q: vec2<f32>, f: f32, dens: f32, foot: f32) -> f32 {
	let i = floor(q * f);
	let h = fract(sin(vec3<f32>(dot(i, vec2<f32>(127.1, 311.7)), dot(i, vec2<f32>(269.5, 183.3)), dot(i, vec2<f32>(419.2, 371.9)))) * 43758.5453);
	let r = 0.16 + 0.22 * h.z;
	let d = length(q * f - i - 0.5 - (h.xy - 0.5) * (1.0 - 2.0 * r)) / r;
	let one = select(0.0, 1.0, fract(h.x * 7.3 + h.y * 3.1) < dens) * (1.0 - smoothstep(0.85, 1.15, d)) * (0.3 + 0.7 * smoothstep(0.5, 0.95, d));
	return mix(one, dens * 0.12, smoothstep(0.25, 0.8, foot * f));
}

fn still_pool(p: vec3<f32>, view: vec3<f32>, dist: f32, fp: f32, uv0: vec2<f32>, tint: vec3<f32>, deep: bool) -> vec3<f32> {
	let t = w.eye.w;
	let eye = w.eye.xyz;
	var slope = pool_slope(p.xy, t, fp);
	// HERO WATER (fix-S: heroWater(p, fp, t) = slope xy, foam z, comes in here too)
	let ring = rings_at(p, fp);
	let wake = wake_at(p, fp, vec2<f32>(0.0), t);
	slope += ring.xy + wake.xy;
	let n = normalize(vec3<f32>(-slope, 1.0));

	// Bed: the straight view moved by what the WAVES bend (not by the flat surface's own shift: the edges stay where they are).
	let zw = project(p).z;
	let b0 = pool_bed(eye, p, zw, uv0);
	let d0 = clamp(p.z - b0.z, 0.0, 12.0);
	let r0 = refract(-view, vec3<f32>(0.0, 0.0, 1.0), 0.75);
	let r1 = refract(-view, n, 0.75);
	let shift = (r1.xy / max(-r1.z, 0.3) - r0.xy / max(-r0.z, 0.3)) * d0;
	var uv = project(b0 + vec3<f32>(shift, 0.0)).xy;
	if (!pic_ok(uv) || scene_z(uv) < zw) { uv = mix(uv0, uv, 0.35); }
	if (!pic_ok(uv) || scene_z(uv) < zw) { uv = uv0; }
	let bed = pool_bed(eye, p, zw, uv);
	let depth = clamp(p.z - bed.z, 0.0, 12.0);
	var under = to_linear(textureSampleLevel(scene, lsamp, uv, 0.0).rgb);

	// Light net on the bed and on the walls below the water only, along the key light.
	let sun_on = clamp(w.sun.w / 2.2, 0.0, 1.0);
	let l = select(vec3<f32>(0.18, 0.12, 0.98), w.sun.xyz, w.sun.z > 0.2);
	let q = bed.xy - l.xy / l.z * bed.z;
	let net = pool_net(q, t, fp * max(scene_z(uv) / zw, 1.0));
	under *= 1.0 + (net - 1.0) * (0.30 + 0.45 * sun_on) * smoothstep(0.02, 0.45, depth) * exp(-depth * 0.16);

	// Colour by the way the light goes through the water, from the game's own tint of this pool.
	let hue = pow(tint / max(max(tint.r, max(tint.g, tint.b)), 1e-3), vec3<f32>(2.2));
	let path = depth * (1.0 + 1.0 / max(-r1.z, 0.35));
	let keep = exp(-path * (vec3<f32>(0.05) - log(max(hue, vec3<f32>(0.03))) * 0.26));
	let body = mix(hue, vec3<f32>(luma(hue)), 0.25) * vec3<f32>(0.50, 0.92, 1.0) * (0.060 + 0.045 * sun_on);
	under = under * keep + body * (1.0 - exp(-path * 0.16));
	if (deep) {
		// The game's own layers are the colour; the waves move them and light their slopes.
		var ud = project(p + vec3<f32>(slope * 5.0, 0.0)).xy;
		if (!pic_ok(ud)) { ud = uv0; }
		let own = to_linear(textureSampleLevel(scene, lsamp, ud, 0.0).rgb);
		under = own * clamp(1.0 + dot(slope, l.xy) * 5.0 + (pool_net(p.xy, t, fp) - 1.0) * 0.22, 0.35, 2.2);
	}

	// One sharp reflection. Calmer than the waves that bend the bed, so arches and stairs stay readable.
	let nr = normalize(vec3<f32>(-slope * 0.30, 1.0));
	let rr = reflect(-view, nr);
	let r = normalize(vec3<f32>(rr.xy, max(rr.z, 0.02)));
	var refl = water_miss(p, r, env(r, body), body);
	let far = project(p + r * 300.0);
	if (on_screen(far) && scene_z(far.xy) > w.proj.w * 0.9) { refl = to_linear(textureSampleLevel(scene, lsamp, far.xy, 0.0).rgb); }
	//POOLRAY let hit = liq_trace(p + vec3<f32>(0.0, 0.0, 0.02), r, 0.02); refl = mix(refl, hit.rgb, hit.w);
	if (deep) { refl = mix(refl, luma(refl) * hue / max(luma(hue), 0.05), 0.35); }
	let fres = clamp((0.02 + 0.98 * pow(1.0 - clamp(dot(nr, view), 0.0, 1.0), 5.0)) * 1.25 + 0.015, 0.0, 0.92);
	var col = mix(under, refl, fres);
	let e = 700.0 / (1.0 + fp * 90.0);
	col += vec3<f32>(1.0, 0.97, 0.9) * min(pow(max(dot(n, normalize(l + view)), 0.0), e * 2.5), 0.5) * sun_on * 0.22;
	// Soft wet line at the edge.
	if (!deep) { col *= mix(0.72, 1.0, smoothstep(0.0, 0.10, depth)); }
	// Clear water: the rings only bend the picture, a stroke leaves fine bubbles, never a white sheet.
	let froth = clamp(wake.z, 0.0, 1.0) * 0.4 + clamp(ring.z, 0.0, 1.0) * 0.06;
	if (froth < 0.01) { return col; }
	let fine = max(pool_bubbles(p.xy, 19.0, froth, fp), pool_bubbles(p.yx * 1.03 + 7.7, 37.0, froth, fp));
	return mix(col, vec3<f32>(luma(env(vec3<f32>(0.0, 0.0, 1.0), body))) * 0.8 + col * 0.6, fine * 0.7);
}
