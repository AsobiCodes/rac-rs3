
// FURS0001. Per-instance controls are in metres. Only the tail is already skinned.
struct PortraitVertex {
    @builtin(position) pos: vec4f,
    @location(0) n: vec3f,
    @location(1) t: vec3f,
    @location(2) eye: vec3f,
    @location(3) dye: vec3f,
    @location(4) along: f32,
}

@vertex fn portrait_vs(
    @builtin(vertex_index) vertex: u32, @builtin(instance_index) strand: u32,
    @location(0) a: vec4f, @location(1) b: vec4f, @location(2) c: vec4f, @location(3) d: vec4f,
    @location(4) rgb: vec4f, @location(5) normal: vec4f,
    @location(6) hx: vec4f, @location(7) hy: vec4f, @location(8) hz: vec4f,
    @location(9) placement: vec4f, @location(10) head_count: f32,
) -> PortraitVertex {
    let i = vertex / 2u;
    let points = mat4x3f(a.xyz, b.xyz, c.xyz, d.xyz);
    var p = points[i];
    var t = points[min(i + 1u, 3u)] - points[max(i, 1u) - 1u];
    var n = normal.xyz;
    if strand < u32(head_count) {
        let skin = transpose(mat3x4f(hx, hy, hz));
        p = skin * vec4f(p, 1.);
        t = skin * vec4f(t, 0.);
        n = skin * vec4f(n, 0.);
    }
    let local = p * placement.w + placement.xyz;
    let scale = abs(f.appearance.w) * (0.90 + 0.10 * f.screen.w);
    let lift = select(0., -f.background.w * 0.1 * (1.-f.screen.w), f.appearance.w < 0.);
    let center = rotate(vec3f(local.x, local.z, -local.y)) * scale + vec3f(f.motion.z, lift, 0.);
    let eye = vec3f(0., 0., f.lens.w) - center;
    let tangent = rotate(vec3f(t.x, t.z, -t.y));
    let side = cross(tangent, eye);
    let width = a.w * vec4f(1., .90, .57, .047)[i] * placement.w * scale;
    let edge = select(-width, width, (vertex & 1u) != 0u);
    let q = center + side * (edge * inverseSqrt(max(1.e-20, dot(side, side))));
    let w = 1. - q.z / f.lens.w;
    let pos = vec4f(q.xy / 1.30, (0.5 - 0.23 * q.z) * w, w);
    let pigment = rgb.xyz * select(1., .88, c.w == 6.);
    return PortraitVertex(pos, rotate(vec3f(n.x, n.z, -n.y)), tangent, eye, pigment, vec4f(0., .32, .68, 1.)[i]);
}

// Studio wrap and tangent sheen with the live stage lights. Pigment is linear.
@fragment fn portrait_fs(v: PortraitVertex) -> @location(0) vec4f {
    let n = normalize(v.n + vec3f(0., 0., 1.e-7));
    let t = normalize(v.t + vec3f(0., 0., 1.e-9));
    let eye = normalize(v.eye);
    let l = normalize(f.light.rgb);
    let nl = dot(n, l);
    let tl = dot(t, l);
    let th = dot(t, normalize(eye + l));
    let wrap = max(0., (.08 + nl) / 1.08);
    let strand = sqrt(max(.001, 1. - tl * tl));
    let diffuse = f.fill.rgb * .70 + f.key.rgb * wrap * (.55 + .45 * strand);
    let grazing = 1. - saturate(dot(n, eye));
    let rim = grazing * grazing * max(-nl, 0.);
    let sheen = exp(-13. * th * th) * pow(wrap, .63);
    let shine = .038 * sheen * f.key.rgb + .26 * rim * f.rim.rgb;
    let tint = v.dye * diffuse + shine * (.065 + sqrt(max(v.dye, vec3f(0.))) * .76);
    let radiance = .49 * mix(.32, 1.38, v.along) * tint + .36 * v.dye * diffuse;
    let x = max(radiance, vec3f(0.));
    let display = select(1.055 * pow(x, vec3f(1./2.4)) - .055, 12.92 * x, x <= vec3f(.0031308));
    return vec4f(select(display, x, f.motion.w > .5), 1.);
}
