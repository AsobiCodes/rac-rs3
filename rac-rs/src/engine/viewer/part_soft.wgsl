// [PC] Particles Enhanced (partfx.rs; with Lighting Enhanced): the same particles in their own pass, fading out where they
// meet the scene (soft.p = (near, far, fade distance, glow gain)); the additive ones also write their light into the glow
// target the bloom adds (post.rs `fs_bright`); its alpha is their cover (the water pass keeps them). Classic draws `fs_part` only.
struct SoftU { p: vec4<f32>, n: vec4<f32>, l: array<vec4<f32>, 16> };
@group(2) @binding(0) var<uniform> soft: SoftU;
@group(2) @binding(1) var soft_depth: texture_depth_multisampled_2d;
struct SoftOut { @location(0) c: vec4<f32>, @location(1) glow: vec4<f32> };

fn soft_fade(pos: vec4<f32>) -> f32 {
	let n = soft.p.x;
	let f = soft.p.y;
	let zs = textureLoad(soft_depth, vec2<i32>(pos.xy), 0);
	let ls = n * f / (f - zs * (f - n));
	let lf = n * f / (f - pos.z * (f - n));
	// A fixed world-space band can swallow a point emitter in a close-up.
	// Limit its angular width while retaining the usual range farther out.
	let fade = max(0.0001, min(soft.p.z, lf * 0.07));
	return clamp((ls - lf) / fade, 0.0, 1.0);
}

// [PC] The effect lights (partfx.rs `lights`, soft.n.x in use) at a smoke particle: no facing, reach falloff squared.
fn fx_smoke(p: vec3<f32>) -> vec3<f32> {
	var acc = vec3<f32>(0.0);
	for (var k = 0u; k < u32(soft.n.x); k++) {
		let a = soft.l[2u * k];
		let d = distance(a.xyz, p);
		if (d >= a.w) { continue; }
		let f = 1.0 - d / a.w;
		acc += soft.l[2u * k + 1u].rgb * f * f;
	}
	return acc;
}

// A blended piece of the scene among the captured layers (l.w = -5, l.z = 1, layer_fx.rs `WorldTri::surface`): no smoke, no glow. It gets
// the haze its neighbours have. `layer_haze` = the GS fog; the studio shader puts the scene's own air in its place (studio/shader.rs).
fn layer_haze(i: VOut, rgb: vec3<f32>) -> vec3<f32> {
	return gs_fog(i, rgb);
}

@fragment fn fs_part_soft(i: VOut) -> SoftOut {
	var c = textureSample(tex, samp, i.uv) * i.c;
	c.a *= soft_fade(i.pos);
	if (i.l.w < -4.5 && i.l.w > -5.5 && i.l.z > 0.5) {
		var h: SoftOut;
		h.c = vec4<f32>(layer_haze(i, c.rgb), c.a);
		h.glow = vec4<f32>(0.0, 0.0, 0.0, c.a);
		return h;
	}
	if (soft.n.x > 0.0) {
		// Grey smoke glows in the light of the fire beside it; coloured (flame) texels keep their colour.
		let mx = max(c.r, max(c.g, c.b));
		let sat = (mx - min(c.r, min(c.g, c.b))) / max(mx, 1e-4);
		c = vec4<f32>(c.rgb + (c.rgb + vec3<f32>(0.03)) * fx_smoke(i.w) * soft.n.y * (1.0 - sat), c.a);
	}
	var o: SoftOut;
	o.c = c;
	// Alpha: the particle's cover, so the water pass leaves particles over water as drawn (waterfx.rs `fs_water`).
	o.glow = vec4<f32>(0.0, 0.0, 0.0, c.a);
	return o;
}

@fragment fn fs_part_soft_add(i: VOut) -> SoftOut {
	var c = textureSample(tex, samp, i.uv) * i.c;
	c.a *= soft_fade(i.pos);
	var o: SoftOut;
	o.c = c;
	o.glow = vec4<f32>(c.rgb * c.a * soft.p.w, max(c.r, max(c.g, c.b)) * c.a);
	return o;
}

// [PC] Water Enhanced with Particles Classic: the pool once more, writing only its cover into the glow alpha (colour masked off),
// so the water pass keeps the particles drawn over the water as they are (waterfx.rs `fs_water`).
@fragment fn fs_part_cover(i: VOut) -> SoftOut {
	let c = textureSample(tex, samp, i.uv) * i.c;
	var o: SoftOut;
	o.c = c;
	o.glow = vec4<f32>(0.0, 0.0, 0.0, c.a);
	return o;
}

@fragment fn fs_part_cover_add(i: VOut) -> SoftOut {
	let c = textureSample(tex, samp, i.uv) * i.c;
	var o: SoftOut;
	o.c = c;
	o.glow = vec4<f32>(0.0, 0.0, 0.0, max(c.r, max(c.g, c.b)) * c.a);
	return o;
}
