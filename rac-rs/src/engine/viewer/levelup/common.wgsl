// The numbers of one moment (gpu.rs `numbers`), the same for every step of the big weapon change.
struct Lamp { at: vec4f, x: vec4f, y: vec4f, c: vec4f } // place (w: 1 = a round spot), half sides, light
struct U {
    vp: mat4x4f,
    was: mat4x4f,            // the picture a 60th of a second ago
    shadow: array<mat4x4f, 4>,  // key, cold rim, warm rim, strip above
    lens: vec4f,             // half width and height at distance 1, shift
    eye: vec4f,
    size: vec4f,             // width, height, seconds, light of the core
    look: vec4f,             // heat of the seams, gain, floor height, 1 = the picture's format encodes by itself
    more: vec4f,             // places per moment, seconds since the last lock, lamps of the old and of the new weapon
    card: vec4f,             // darkness behind the card, exposure, trial number
    core: array<vec4f, 4>,   // place, power
    hot: array<vec4f, 8>,    // sparks (6), seams, flash
    lamp: array<Lamp, 6>,
}
@group(0) @binding(0) var<uniform> u: U;
fn hash1(p: vec3f) -> f32 { var q = fract(p * .1031); q += dot(q, q.zyx + 31.32); return fract((q.x + q.y) * q.z); }
fn noise(p: vec3f) -> f32 {
    let i = floor(p); let f = fract(p); let k = f * f * (3. - 2. * f);
    let a = mix(mix(hash1(i), hash1(i + vec3f(1., 0., 0.)), k.x), mix(hash1(i + vec3f(0., 1., 0.)), hash1(i + vec3f(1., 1., 0.)), k.x), k.y);
    let b = mix(mix(hash1(i + vec3f(0., 0., 1.)), hash1(i + vec3f(1., 0., 1.)), k.x), mix(hash1(i + vec3f(0., 1., 1.)), hash1(i + vec3f(1., 1., 1.)), k.x), k.y);
    return mix(a, b, k.z);
}
// Even noise as the film's materials have it: about .5, `k` octaves; what is finer than a point (`px` = its size in p) fades out.
fn slope(h0: u32, d: vec3f) -> f32 {
    let h = (h0 ^ (h0 >> 15u)) * 2246822519u; let k = h >> 28u; let a = select(d.y, d.x, k < 8u); let b = select(select(d.z, d.x, k == 12u || k == 14u), d.y, k < 4u);
    return select(a, -a, (k & 1u) != 0u) + select(b, -b, (k & 2u) != 0u);
}
fn waves(p: vec3f) -> f32 {
    let f0 = floor(p); let f = p - f0; let k = f * f * f * (f * (f * 6. - 15.) + 10.); let i = vec3u(vec3i(f0));
    let x = vec2u(i.x, i.x + 1u) * 1597334677u; let y = vec2u(i.y, i.y + 1u) * 3812015801u; let z = vec2u(i.z, i.z + 1u) * 2798796415u;
    let a = mix(mix(slope(x.x ^ y.x ^ z.x, f), slope(x.y ^ y.x ^ z.x, f - vec3f(1., 0., 0.)), k.x), mix(slope(x.x ^ y.y ^ z.x, f - vec3f(0., 1., 0.)), slope(x.y ^ y.y ^ z.x, f - vec3f(1., 1., 0.)), k.x), k.y);
    let b = mix(mix(slope(x.x ^ y.x ^ z.y, f - vec3f(0., 0., 1.)), slope(x.y ^ y.x ^ z.y, f - vec3f(1., 0., 1.)), k.x), mix(slope(x.x ^ y.y ^ z.y, f - vec3f(0., 1., 1.)), slope(x.y ^ y.y ^ z.y, f - vec3f(1., 1., 1.)), k.x), k.y);
    return mix(a, b, k.z) * .982;
}
fn many(p: vec3f, k: i32, rough: f32, px: f32) -> f32 {
    var s = 0.; var all = 0.; var a = 1.; var f = 1.;
    for (var i = 0; i < k; i++) {
        let seen = 1. - smoothstep(.4, .9, px * f); all += a;
        if (seen > 0.) { s += waves(p * f + f32(i) * 17.3) * a * seen; }
        a *= rough; f *= 2.;
    }
    return .5 + .5 * s / all;
}
fn cloud(p: vec3f) -> f32 {
    return (noise(p) + noise(p * 2.03 + 7.1) * .6 + noise(p * 4.1 + 3.7) * .36 + noise(p * 8.2 + 1.3) * .216) / 2.176;
}
