// Lens the completed world and its particle energy together. All distances
// use the physical black radius in the live card, independent of resolution.
@group(3) @binding(18) var rf_backdrop: texture_2d<f32>;
@group(3) @binding(19) var rf_light: texture_2d<f32>;

fn rf_visible(pos: vec4f, src: vec2f, size: vec2f) -> f32 {
    // At a viewport boundary fade to the real pixel instead of sampling
    // the stretched edge. Reject foreground surfaces on both sides.
    let inside = min(src, size - src);
    return smoothstep(.5, 3., min(inside.x, inside.y)) * soft_fade(vec4f(src, pos.zw), 0.);
}

@fragment fn fs_rift_bend(i: VOut) -> FxOut {
    let d = (i.uv - .5) * (3.2 / .206);
    let r = length(d);
    let px = max(abs(vec2f(dpdx(d.x), dpdy(d.y))), vec2f(.00001));
    if r <= 1. || r >= 6. { discard; }
    let visibility = clamp(i.col.a * soft_fade(i.pos, 0.), 0., 1.);
    if visibility < .001 { discard; }

    // Blend the thin-lens deflection into a monotone inner profile.
    // Rays must not sample the hole's hidden centre. Magnifying the
    // energy stored behind the core turns it into a second white ring.
    let size = vec2f(textureDimensions(rf_backdrop));
    let axis = d / (r * px);
    let envelope = 1. - smoothstep(3.35, 6., r);
    let inner = .70 * (r - 1.);
    let outer = 4.65 / r;
    let q = inner / outer;
    let bend = inner * inverseSqrt(sqrt(1. + q*q*q*q));
    let offset = axis * (bend * envelope * select(1., .84, i.fb.z > .5));
    let shift = length(offset);
    if shift < .015 { discard; }
    let src = i.pos.xy - offset * min(1., .095 * size.y / shift);
    let weight = visibility * rf_visible(i.pos, src, size);
    let base = textureLoad(rf_backdrop, vec2i(i.pos.xy), 0).rgb;
    let baseLight = textureLoad(rf_light, vec2i(i.pos.xy), 0).rgb;
    var c = mix(base, textureSampleLevel(rf_backdrop, asamp, src/size, 0.).rgb, weight);
    var g = mix(baseLight, textureSampleLevel(rf_light, asamp, src/size, 0.).rgb, weight);

    // In the narrow inner band, bright sources on the other side also
    // form a demagnified arc. Reuse real colour and glow, never a tint.
    let band = smoothstep(1.24, 1.64, r) * (1. - smoothstep(1.8, 2.45, r));
    if band > 0. {
        let centre = i.pos.xy - d / px;
        let other = centre - axis * min(6., 8.55/r - .87);
        let w = visibility * band * rf_visible(i.pos, other, size);
        let b = textureSampleLevel(rf_backdrop, asamp, other/size, 0.).rgb;
        let l = textureSampleLevel(rf_light, asamp, other/size, 0.).rgb;
        let peak = max(b, l);
        let mask = w * smoothstep(.47, .94, max(peak.x, max(peak.y, peak.z)));
        c += .51 * mask * max(b - c, vec3f(0.));
        g += .42 * mask * max(l - g, vec3f(0.));
    }
    return FxOut(vec4f(c, 0.), vec4f(g, 0.));
}
