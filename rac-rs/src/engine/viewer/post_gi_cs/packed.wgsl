// Keep the RGB bytes already quantized by fs_gsrc. Texture conversion
// and arithmetic UNORM unpacking need not round the last bit alike.
// Every byte is exactly representable. Use one multiplication by the
// nearest f32 reciprocal of 255 and take the bits immediately. There
// is no division, unpack intrinsic or following float add to contract.
fn c7_unorm(rgb: u32) -> vec3<i32> {
	let k = (vec3<u32>(rgb) >> vec3<u32>(0u, 8u, 16u)) & vec3<u32>(255u);
	return bitcast<vec3<i32>>(vec3<f32>(k) * bitcast<f32>(0x3b808081u));
}

fn c7_store(nr: vec4<f32>) -> f32 {
	let rgb = pack4x8unorm(nr) & 0x00ffffffu;
	// Both values are in [0,1], so their signed bit distance fits i32.
	let diff = bitcast<vec3<i32>>(nr.xyz) - c7_unorm(rgb);
	if (any(abs(diff) > vec3<i32>(1))) { return bitcast<f32>(0x7e000000u); }
	let d = vec3<u32>(diff + vec3<i32>(1));
	// High byte 42..84 (63 for no correction). With either value of
	// bit 23 the resulting float is finite and normal, as is tag 126.
	let tag = 42u + d.x + (d.y << 2u) + (d.z << 4u);
	return bitcast<f32>((tag << 24u) | rgb);
}

fn c7_normal(encoded: f32, cell: vec2<i32>) -> vec3<f32> {
	let bits = bitcast<u32>(encoded);
	let tag = bits >> 24u;
	if (tag == 126u) { return textureLoad(gi_in, cell, 0).xyz; }
	let lanes = vec3<u32>(tag - 42u) >> vec3<u32>(0u, 2u, 4u);
	let diff = vec3<i32>(lanes & vec3<u32>(3u)) - vec3<i32>(1);
	return bitcast<vec3<f32>>(c7_unorm(bits) + diff);
}
