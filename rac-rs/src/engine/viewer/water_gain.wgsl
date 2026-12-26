// [R3] The gain layers of a water patch (prims.rs `GAIN`, gpu/part_pipes.rs `GAIN_PIPE`; R&C3's lava and plasma). One quad carries the
// GS mask pass and the layer pass after it: uv and the colour's alpha are the mask's (ALPHA 0x6a, frame alpha Ad = At * Av >> 7),
// the normal's xy and the colour's rgb the layer's uv and vertex colour. k = Ad / 128 (the texel alpha arrives doubled, the vertex
// alpha as Av / 128; the GS clamps Ad at 255).
fn gain_k(i: VOut) -> f32 {
	return min(textureSample(tex, samp, i.uv).a * i.c.a, 255.0 / 128.0);
}

// Cd * (1 + k), k up to 2, on a target that clamps the fragment at 1: (1 + min(k, 1)) here, (1 + max(k - 1, 0) / 2) in fs_gain_k2
// (blend Cd * fragment + Cd).
@fragment fn fs_gain_k(i: VOut) -> @location(0) vec4<f32> {
	return vec4<f32>(vec3<f32>(min(gain_k(i), 1.0)), 0.0);
}

@fragment fn fs_gain_k2(i: VOut) -> @location(0) vec4<f32> {
	return vec4<f32>(vec3<f32>(max(gain_k(i) - 1.0, 0.0) * 0.5), 0.0);
}

// Cs: the layer's texel x its vertex colour with the scene fog (as fs_part_fog).
fn gain_cs(i: VOut) -> vec3<f32> {
	let c = textureSample(tex, samp, i.n.xy).rgb * i.c.rgb;
	let d = distance(i.w, u.eye.xyz);
	let f = clamp(u.fog.z + (d - u.fog.x) * (u.fog.w - u.fog.z) / max(u.fog.y - u.fog.x, 0.001), min(u.fog.z, u.fog.w), 255.0) / 255.0;
	return mix(u.fog_colour.rgb, c, f);
}

// ALPHA 0x58: Cs * k, added to the frame.
@fragment fn fs_gain_cs(i: VOut) -> @location(0) vec4<f32> {
	return vec4<f32>(gain_cs(i) * gain_k(i), 0.0);
}

// ALPHA 0x51, Cd * (1 + k) - Cs * k = (Cd - Cs * k / (1 + k)) * (1 + k): this part is subtracted from the frame BEFORE the two
// factor draws, so the one clamp at white falls on the end result as the GS's does.
@fragment fn fs_gain_sub(i: VOut) -> @location(0) vec4<f32> {
	let k = gain_k(i);
	return vec4<f32>(gain_cs(i) * k / (1.0 + k), 0.0);
}
