
// Broad specular response for ordinary surfaces. Only the mirror material
// reproduces a single sharp image. Keep the original finish for comparison.
const MK_SOFT_METAL: bool = true;
override MK_NO_CHROME: bool = false;

// Sample a projected cone, not a reflected copy of the floor. Depth is
// linear in the previous camera. A crossing can contribute over a distance
// proportional to the cone's radius. Reject foreground objects far off the
// ray, self intersections, sky texels and the outside of the previous view.
fn metal_cone_tap(a: vec4<f32>, b: vec4<f32>, t: f32, slope: f32, scale: f32,
                  dim: vec2<f32>, lod_max: f32) -> vec4<f32> {
	let c = a + b * t;
	let inv_z = 1.0 / max(c.w, 0.1);
	let uv = c.xy * vec2<f32>(0.5, -0.5) * inv_z + 0.5;
	let edge = min(min(uv.x, uv.y), 1.0 - max(uv.x, uv.y));
	if (edge <= 0.0 || c.w <= 0.1) { return vec4<f32>(0.0); }
	let radius = slope * t;
	let footprint = 2.0 * scale * radius * inv_z;
	let lod = clamp(log2(1.0 + footprint) + u.metal[11].w, 0.0, lod_max);
	let d = metal_ssr_depth(uv, dim);
	let col = textureSampleLevel(metal_ssr_c, metal_samp, uv, lod);
	let tol = 0.08 + radius + t * 0.27;
	let contact = 1.0 - smoothstep(0.1 * tol, tol, abs(d - c.w));
	let in_frame = smoothstep(0.0, max(u.metal[9].y, 0.5 * footprint / dim.y), edge);
	let wt = in_frame * contact * (1.0 - col.a);
	return vec4<f32>(col.rgb * col.rgb * wt, wt);
}

// Use the current normal and the reprojected *surface*, not a screen-locked
// highlight. Treat the four overlapping footprints as a radiance estimate.
// Confidence fades to zero rather than exposing the back of an occluder.
fn metal_cone(p: vec3<f32>, r: vec3<f32>, rough: f32, fallback: vec3<f32>) -> vec3<f32> {
	if (MK_AUX_VIEW || u.keep_tail.x > 0.0 || u.metal[2].z < 0.5) { return fallback; }
	let vp = mat4x4<f32>(u.metal[4], u.metal[5], u.metal[6], u.metal[7]);
	let a = vp * vec4<f32>(p, 1.0);
	if (a.w <= 0.1) { return fallback; }
	let b = vp * vec4<f32>(r, 0.0);
	let dim = vec2<f32>(textureDimensions(metal_ssr_d));
	let lod_max = f32(textureNumLevels(metal_ssr_c) - 1u);
	let scale = 0.5 * dim.y * length(vec3<f32>(vp[0].y, vp[1].y, vp[2].y));
	let slope = max(0.08, rough * rough * u.metal[11].z);
	let reach = min(max(0.5, u.metal[3].x), max(0.5, u.metal[13].y));
	let s0 = metal_cone_tap(a, b, 0.10 * reach, slope, scale, dim, lod_max);
	let s1 = metal_cone_tap(a, b, 0.25 * reach, slope, scale, dim, lod_max);
	let s2 = metal_cone_tap(a, b, 0.49 * reach, slope, scale, dim, lod_max);
	let s3 = metal_cone_tap(a, b, 0.80 * reach, slope, scale, dim, lod_max);
	let sum = s0 + s1 + 0.85 * s2 + 0.55 * s3;
	let weight = (1.0 - 0.65 * rough) * smoothstep(0.0, 1.25, sum.a);
	return mix(fallback, sum.rgb / max(sum.a, 0.0001), weight);
}

// Keep the sky behind the level geometry. A rough surface integrates one
// wide lobe. The nearest six sun-map probes and the previous sky coverage
// determine the visibility of that lobe, including views under a roof.
fn metal_soft_sky(p: vec3<f32>, r: vec3<f32>, rough: f32) -> f32 {
	let occl = clamp(u.metal[11].y, 0.0, 1.0);
	if (MK_AUX_VIEW || u.keep_tail.x > 0.0 || occl <= 0.0) { return 1.0; }
	let sun = skyvis_sun(p, r);
	if (sun.x <= 0.0) { return 1.0 - occl; }
	var screen = vec2<f32>(1.0, 0.0);
	if (u.metal[2].z >= 0.5) {
		let vp = mat4x4<f32>(u.metal[4], u.metal[5], u.metal[6], u.metal[7]);
		screen = skyvis_screen(vp, p, r, MK_SKY_CONE.x + MK_SKY_CONE.y * rough);
	}
	return 1.0 - occl * (1.0 - skyvis_open(sun, screen));
}

// The retail material already includes lighting. Modulate that energy with
// a broad reflected lobe. Painted clear coat has a neutral dielectric F0,
// bare metal reflects its own tint. Roughness also widens the GGX highlight.
// No extra detail texture, screen noise, artificial blur of the base or
// specular colour added independently of the player's reflection strength.
fn metal_finish(i: VOut, base: vec3<f32>, n: vec3<f32>, v: vec3<f32>, ndv: f32,
                kind: u32, material_rough: f32, metalness: f32) -> vec3<f32> {
	let brushed = kind == 2u;
	let painted = kind == 3u;
	let lum = metal_lum(base);
	let tint = clamp(base / max(lum, 0.02), vec3<f32>(0.0), vec3<f32>(2.0));
	let k = u.metal[0];
	let strength = clamp(k.x, 0.0, 1.0);
	let coat = select(metalness, 0.25 * metalness, painted);
	let recess = 1.0 - smoothstep(0.018, 0.28, lum);
	let rough = clamp(material_rough + select(0.0, 0.12, brushed) + select(0.0, 0.045, painted)
		+ 0.12 * recess * clamp(u.metal[10].w, 0.0, 1.0), 0.08, 0.96);
	var lin = base;
	if (strength > 0.0) {
		let r = reflect(-v, n);
		let ground = metal_ground();
		let loc = metal_local(i.w);
		let room = select(ground * ground, loc.rgb, loc.a > 0.5);
		let vis = metal_soft_sky(i.w, r, rough);
		var env = room;
		var ref_light = room;
		if (vis > 0.0) {
			env = mix(room, metal_world(r, rough, u.metal[11].x), vis);
			ref_light = mix(room, metal_world(n, 1.0, 0.0), vis);
		}
		env = metal_cone(i.w, r, rough, env);
		let eye_fade = pow(1.0 - ndv, 5.0);
		let gloss = 1.0 - rough;
		let f0 = mix(k.y, 0.52, coat);
		let f = mix(f0, max(f0, gloss), eye_fade);
		let angle = mix(u.metal[10].x, u.metal[10].y, eye_fade);
		let weight = clamp(f * angle * gloss * strength, 0.0, 0.68);
		let ref_lum = max(metal_lum(ref_light), 0.025);
		let hue = mix(vec3<f32>(1.0), tint, clamp(coat * u.metal[10].z * (1.0 - eye_fade), 0.0, 1.0));
		let reflectance = min(env / ref_lum, vec3<f32>(MK_RMAX));
		lin = mix(base, lum * hue * reflectance, weight);
	}
	let spec = mix(vec3<f32>(k.y), tint * clamp(sqrt(lum) * 1.3 + 0.2, 0.3, 1.0), coat);
	lin += spec * metal_lights(i, n, v, max(rough, u.metal[3].z)) * 0.31830989;
	let subdued = (i.metal & 2u) != 0u || (i.c.a >= 0.0 && i.l.w < -4.125 && i.l.w > -4.5);
	if (subdued) { lin = mix(base, lin, clamp(u.metal[2].x, 0.0, 1.0)); }
	return sqrt(max(lin, vec3<f32>(0.0)));
}
