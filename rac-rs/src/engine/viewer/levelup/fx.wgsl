// Sparks and steam over the finished light (after common.wgsl). Both know how far the weapon is and go behind it.
@group(1) @binding(0) var depth: texture_depth_2d;
fn far_of(d: f32) -> f32 { let k = 12. / 11.95; return k * .05 / max(k - d, 1e-5); }

struct Streak { @location(0) p: vec3f, @location(1) across: f32, @location(2) c: vec3f, @location(3) half: f32 }
struct StreakOut { @builtin(position) pos: vec4f, @location(0) across: f32, @location(1) c: vec3f, @location(2) half: f32 }
@vertex fn vs_streak(i: Streak) -> StreakOut { return StreakOut(u.vp * vec4f(i.p, 1.), i.across, i.c, i.half); }
@fragment fn fs_streak(i: StreakOut) -> @location(0) vec4f {
    let behind = far_of(textureLoad(depth, vec2i(i.pos.xy), 0)) - far_of(i.pos.z);
    // Light first, then the cut at 1, as the film has it: a fresh spark is so bright that its soft edge is white too and it looks thick.
    // It never loses its own warm colour.
    let cover = clamp((1. - abs(i.across)) * i.half * .5, 0., 1.); let c = i.c * cover * cover; let top = max(c.r, max(c.g, c.b));
    return vec4f(mix(min(c, vec3f(1.)), c / max(top, 1.), .45) * clamp(behind * 400. + 1., 0., 1.), 0.);
}

// One puff: place and size, seed, age, how thick; its two sides in the world; the light of the hot core that reaches it.
struct Puff { @location(0) at: vec4f, @location(1) look: vec4f, @location(2) a: vec3f, @location(3) b: vec3f, @location(4) core: vec3f, @location(5) core_at: vec3f }
struct PuffOut { @builtin(position) pos: vec4f, @location(0) q: vec2f, @location(1) @interpolate(flat) look: vec4f, @location(2) @interpolate(flat) rim: vec3f, @location(3) @interpolate(flat) key: vec3f, @location(4) @interpolate(flat) hot: vec3f, @location(5) @interpolate(flat) core: vec3f }
@vertex fn vs_puff(i: Puff, @builtin(vertex_index) n: u32) -> PuffOut {
    let q = array<vec2f, 6>(vec2f(-1., -1.), vec2f(1., -1.), vec2f(1., 1.), vec2f(-1., -1.), vec2f(1., 1.), vec2f(-1., 1.))[n];
    let c = cross(i.a, i.b); var o: PuffOut;
    o.pos = u.vp * vec4f(i.at.xyz + (i.a * q.x + i.b * q.y) * i.at.w, 1.);
    let rim = normalize(u.lamp[1].at.xyz - i.at.xyz); let key = normalize(u.lamp[0].at.xyz - i.at.xyz); let hot = normalize(i.core_at - i.at.xyz + 1e-5);
    o.q = q; o.look = i.look; o.core = i.core;
    o.rim = vec3f(dot(rim, i.a), dot(rim, i.b), dot(rim, c)); o.key = vec3f(dot(key, i.a), dot(key, i.b), dot(key, c)); o.hot = vec3f(dot(hot, i.a), dot(hot, i.b), dot(hot, c));
    return o;
}
fn wrap(n: vec3f, l: vec3f, w: f32) -> f32 { return pow(max((dot(n, l) + w) / (1. + w), 0.), 1.4); }
@fragment fn fs_puff(i: PuffOut) -> @location(0) vec4f {
    let r2 = dot(i.q, i.q); if (r2 > 1.) { discard; }
    let age = i.look.y; let p = vec3f(i.q, i.look.x + age * .9) * 1.9;
    let bend = vec2f(noise(p * 1.1 + 31.), noise(p * 1.1 + 57.)) - .5; let f = cloud(p + vec3f(bend, 0.) * 1.1);
    let n = normalize(vec3f(i.q + (vec2f(cloud(p + 11.), cloud(p + 23.)) - .5) * 2.6, sqrt(max(1. - r2, .02))));
    let body = clamp((.95 - r2) / .9, 0., 1.); let th = .36 + age * .16;
    let behind = far_of(textureLoad(depth, vec2i(i.pos.xy), 0)) - far_of(i.pos.z);
    let a = clamp((f * (.45 + body * .75) - th) / .22, 0., 1.) * body * i.look.z * clamp(behind * 14. + .3, 0., 1.);
    let c = vec3f(.62, .82, 1.) * 2.1 * wrap(n, i.rim, .55) + vec3f(.90, .96, 1.) * .38 * wrap(n, i.key, .45) + i.core * wrap(n, i.hot, .6) + vec3f(.010, .013, .018);
    return vec4f(c * a, a);
}
