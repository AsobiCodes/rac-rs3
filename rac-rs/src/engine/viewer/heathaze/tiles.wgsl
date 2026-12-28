// Each 32-pixel interval stores the columns covering that axis. Their
// intersection is the tile mask. Low bit first preserves the original sum.
@group(1) @binding(0) var<uniform> axes: array<vec4<u32>, 64>;

@fragment fn fs_tiles(v: VO) -> @location(0) vec4<f32> {
	let c0 = vec2<i32>(v.pos.xy);
	let cell = vec2<u32>(v.pos.xy) / 32u;
	var bits = axes[cell.x / 4u][cell.x % 4u] & axes[32u + cell.y / 4u][cell.y % 4u];
	let nl = i32(u.prm.w);
	if (bits == 0u && nl == 0) { discard; }
	let hs = vec2<i32>(textureDimensions(lin));
	let uv = v.pos.xy * u.size.zw;
	let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
	let eye = u.cam[0].xyz;
	let d = u.cam[1].xyz + u.cam[2].xyz * ndc.x + u.cam[3].xyz * ndc.y;
	let dl = length(d);
	let z = depth_at(c0, hs);
	var heat = 0.0;
	loop {
		if (bits == 0u || heat >= 1.0) { break; }
		let k = firstTrailingBit(bits);
		bits = bits & (bits - 1u);
		heat += col_heat(i32(k), eye, d, z, dl);
	}
	for (var k = 0; k < nl && heat < 1.0; k++) {
		heat += lava_heat(k, eye, d, z, dl);
	}
	heat = min(heat, 1.0);
	if (heat < 0.002) { discard; }
	let off = wobble(v.pos.xy, heat);
	let zs = depth_at(vec2<i32>(v.pos.xy + off), hs);
	if (zs < z - max(0.3, 0.08 * z)) { discard; }
	// RGB writes only. Destination alpha survives on every path.
	return textureSampleLevel(src, samp, (v.pos.xy + off) * u.size.zw, 0.0);
}
