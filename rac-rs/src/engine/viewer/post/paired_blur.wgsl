struct PairedBlur {
    @location(0) ao: vec4<f32>,
    @location(1) bounce: vec4<f32>,
}

@fragment fn fs_paired_blur(v: VO) -> PairedBlur {
    let c = vec2<i32>(v.pos.xy);
    let hs = vec2<i32>(textureDimensions(lin));
    let axis = select(vec2<i32>(1, 0), vec2<i32>(0, 1), p.grade.z > 0.5);
    let z0 = textureLoad(lin, c, 0).r;
    var occlusion = 0.0;
    var bounce = vec3<f32>(0.0);
    var wsum = 0.0;
    for (var k = -3; k <= 3; k++) {
        let q = clamp(c + axis * k, vec2<i32>(0), hs - vec2<i32>(1));
        let z = textureLoad(lin, q, 0).r;
        let w = exp(-f32(k * k) / 8.0) * max(0.0, 1.0 - abs(z - z0) / (0.05 * z0 + 0.05));
        occlusion += textureLoad(ao_in, q, 0).r * w;
        bounce += textureLoad(gi_in, q, 0).rgb * w;
        wsum += w;
    }
    return PairedBlur(vec4<f32>(occlusion / max(wsum, 1e-4), 0.0, 0.0, 0.0),
                      vec4<f32>(bounce / max(wsum, 1e-4), 1.0));
}
