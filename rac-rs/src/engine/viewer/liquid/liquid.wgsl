// A liquid behind glass (liquid.rs). Places and lengths are in lengths of the window: x to the muzzle, y left, z up. `px` = the size of
// a point there: what is finer fades out, so nothing flickers. Nothing here repeats: the noise has no period one could see.
// How much mirror picture the look just asked for wants (`Look::shine`): `lq_glass` sets it, `lq_shine` after it uses it.
var<private> lq_mirror: f32 = 1.;
struct LqSeen { light: vec3f, frost: f32 }
fn lq_hash(i: vec3i) -> vec3f {
    var h = vec3u(i) * vec3u(1597334677u, 3812015801u, 2798796415u); var k = h.x ^ h.y ^ h.z;
    k = (k ^ (k >> 15u)) * 2246822519u; k = k ^ (k >> 13u); let a = k * 3266489917u; let b = (a ^ (a >> 16u)) * 668265263u; let c = (b ^ (b >> 14u)) * 374761393u;
    return vec3f(vec3u(a, b, c) >> vec3u(8u)) / 16777216.;
}
fn lq_slope(i: vec3i, d: vec3f) -> f32 { return dot(lq_hash(i) * 2. - 1., d); }
// Smooth noise about 0, mostly within +-.6.
fn lq_noise(p: vec3f) -> f32 {
    let f0 = floor(p); let i = vec3i(f0); let f = p - f0; let k = f * f * f * (f * (f * 6. - 15.) + 10.);
    let a = mix(mix(lq_slope(i, f), lq_slope(i + vec3i(1, 0, 0), f - vec3f(1., 0., 0.)), k.x), mix(lq_slope(i + vec3i(0, 1, 0), f - vec3f(0., 1., 0.)), lq_slope(i + vec3i(1, 1, 0), f - vec3f(1., 1., 0.)), k.x), k.y);
    let b = mix(mix(lq_slope(i + vec3i(0, 0, 1), f - vec3f(0., 0., 1.)), lq_slope(i + vec3i(1, 0, 1), f - vec3f(1., 0., 1.)), k.x), mix(lq_slope(i + vec3i(0, 1, 1), f - vec3f(0., 1., 1.)), lq_slope(i + vec3i(1, 1, 1), f - vec3f(1., 1., 1.)), k.x), k.y);
    return mix(a, b, k.z);
}
fn lq_many(p: vec3f, n: i32, px: f32) -> f32 {
    var s = 0.; var a = 1.; var f = 1.;
    for (var i = 0; i < n; i++) {
        let seen = 1. - smoothstep(.3, .8, px * f); if (seen <= 0.) { break; }
        s += lq_noise(p * f + f32(i) * 19.7) * a * seen; a *= .52; f *= 2.03;
    }
    return s;
}
// One sheet of the streams: x how much is there, y its soft bright folds.
fn lq_sheet(p0: vec3f, t: f32, px: f32) -> vec2f {
    let p = p0 * vec3f(.55, 1., 1.);
    let w = vec3f(lq_noise(p * .8 + vec3f(3.1, 0., t * .31)), lq_noise(p * .8 + vec3f(t * .27, 41.3, 0.)), lq_noise(p * .8 + vec3f(0., t * .29, 77.7)));
    let q = p + w * 1.25 + vec3f(-t * .42, 0., t * .06);
    let x = vec3f(lq_noise(q * 1.7 + vec3f(11., t * .37, 0.)), lq_noise(q * 1.7 + vec3f(0., 23., t * .33)), lq_noise(q * 1.7 + vec3f(t * .35, 0., 57.)));
    let r = q + x * .62;
    let fold = max(1. - abs(lq_noise(r * 1.25 + 9.3)) * 2.1, 0.);
    return vec2f(smoothstep(-.35, .60, lq_many(r * 1.15, 4, px * 1.15)), fold * fold * fold * (1. - smoothstep(.3, .9, px * 2.)));
}
// Small round bubbles on their way up: x their clear bright edge, y the dark inside.
fn lq_bubbles(p0: vec3f, r: vec3f, t: f32, px: f32, share: f32, cell: f32) -> vec2f {
    var out = vec2f(0.); if (share <= 0.) { return out; }
    for (var i = 0; i < 11; i++) {
        var p = (p0 + r * (cell * .5 * (f32(i) + .3))) / cell;
        let way = lq_hash(vec3i(vec2i(floor(p.xy)), 913)); p.z -= t * (.55 + .9 * way.x) + way.y * 17.;
        let at = floor(p); let h = lq_hash(vec3i(at)); if (h.x > share) { continue; }
        let big = mix(.05, .24, h.y * h.y * h.y * h.y); let sway = vec2f(sin(t * 1.9 + h.y * 40.), cos(t * 1.6 + h.z * 40.)) * .07;
        let c = at + .5 + vec3f((h.yz - .5) * .34 + sway, 0.) - p;
        let d = length(c - r * dot(c, r)) / big; let soft = clamp(px / cell / big, .04, 1.);
        if (d > 1. + soft) { continue; }
        let seen = (1. - smoothstep(.5, 1.4, px / cell / big)) * (1. - f32(i) * .07);
        let edge = .55 * d * d * smoothstep(.30, 1., d) * (1. - smoothstep(1. - soft, 1. + soft, d));
        let c2 = c - r * dot(c, r) + vec3f(0., 0., 1.) * big * .45; let spark = 1. - smoothstep(.10, .30, length(c2) / big);
        out = max(out, vec2f(edge * .8 + spark, 1. - smoothstep(.6, 1., d)) * seen);
    }
    return out;
}
// Ice needles, straight and crossing, in four directions of their own.
fn lq_needles(q: vec3f) -> f32 {
    var way = array<vec4f, 4>(vec4f(.361, .931, .050, 3.), vec4f(.804, -.553, .221, 29.), vec4f(-.250, .350, .901, 61.), vec4f(.618, .399, -.668, 83.)); var s = 0.;
    for (var i = 0; i < 4; i++) {
        let d = way[i].xyz; let along = d * dot(q, d); let p = (q - along) * 58. + along * 7. + way[i].w;
        let line = clamp(1. - abs(lq_noise(p)) * 3.4, 0., 1.);
        s = max(s, line * line * clamp((.62 + lq_noise(p * .21 + 9.)) * 1.5, 0., 1.));
    }
    return s;
}
// A lamp's mirror picture on the glass: n and v (to the eye) in the world, so that it stays when the weapon turns.
fn lq_shine(n: vec3f, v: vec3f, ice: f32, px: f32) -> vec3f {
    let r = reflect(-v, n); let f = .04 + .96 * pow(1. - clamp(dot(n, v), 0., 1.), 5.); let w = clamp(px * 6., .004, .2);
    let lamp = smoothstep(.50 - w, .50 + w, r.z) * (1. - smoothstep(.80 - w, .80 + w, r.z)) + .55 * smoothstep(.40 - w, .40 + w, r.z) * (1. - smoothstep(.44 - w, .44 + w, r.z));
    return vec3f(.62, .86, 1.) * lamp * (.20 + 1.8 * f) * (1. - .85 * ice) * (.35 + .65 * smoothstep(-.9, .6, r.x)) * lq_mirror;
}
// The same share for the surroundings the glass mirrors.
fn lq_coat() -> f32 { return mix(.25, 1., lq_mirror); }
// Plates: x the way to the nearest crack between two of them, y the plate's own number, z the way to its middle.
fn lq_plates(p: vec3f) -> vec3f {
    let f0 = floor(p); let i0 = vec3i(f0); let f = p - f0; var a = 9.; var near = vec3f(0.); var own = 0.;
    for (var k = 0; k < 27; k++) {
        let o = vec3i(k % 3, (k / 3) % 3, k / 9) - 1; let h = lq_hash(i0 + o); let r = vec3f(o) + .15 + h * .7 - f; let d = dot(r, r);
        if (d < a) { a = d; near = r; own = h.z; }
    }
    var b = 9.;
    for (var k = 0; k < 27; k++) {
        let o = vec3i(k % 3, (k / 3) % 3, k / 9) - 1; let r = vec3f(o) + .15 + lq_hash(i0 + o) * .7 - f; let e = r - near;
        if (dot(e, e) > .0001) { b = min(b, dot((near + r) * .5, normalize(e))); }
    }
    return vec3f(b, own, sqrt(a));
}
fn lq_warp(p: vec3f, t: f32) -> vec3f {
    return vec3f(lq_noise(p + vec3f(3.1, 0., t)), lq_noise(p + vec3f(t * .9, 41.3, 0.)), lq_noise(p + vec3f(0., t * 1.1, 77.7)));
}
// Threads of light: thin bright lines where a noise turns its sign.
fn lq_threads(p: vec3f, t: f32, px: f32, thin: f32, rough: f32) -> f32 {
    let w = p + lq_warp(p * .9, t) * 1.1; let r = w + lq_warp(w * 2.3 + 9., t * 1.7) * .35; let wide = thin + px * 1.5;
    let jag = lq_many(p * 5.5 + w + vec3f(0., t * 2.1, 0.), 3, px * 5.5) * rough;
    let l = wide / (wide + abs(lq_noise(r * 1.3 + vec3f(0., 0., t * .4)) + jag)); return l * l * thin / wide * smoothstep(-.30, .25, lq_noise(r * .7 + 31.));
}
// Stars far inside, each in a cell of its own.
fn lq_stars(p: vec3f, r: vec3f, t: f32, px: f32, cell: f32) -> f32 {
    var s = 0.;
    for (var i = 0; i < 6; i++) {
        let c = (p + r * cell * f32(i)) / cell; let at = floor(c); let h = lq_hash(vec3i(at)); if (h.x > .22) { continue; }
        let e = at + .25 + vec3f(h.zy, h.x * 4.5) * .5 - c; let d = length(e - r * dot(e, r)) * cell; let bright = lq_hash(vec3i(at) + 71).x; let big = max(.0013 + .0034 * bright * bright * bright * bright, px * .7);
        s += exp(-d * d / (big * big)) * (.25 + 1.8 * bright * bright) * (.72 + .28 * sin(t * (2. + 5. * h.z) + h.y * 40.)) * min(1., .0028 / big + .25);
    }
    return s;
}
// The liquids that are more than streams (`Look::own`).
fn lq_own(k: LqLook, q: vec3f, r: vec3f, n: vec3f, v: vec3f, time: f32, px: f32) -> vec3f {
    let g = 4. * k.fine; let D = k.depth;
    if (k.own.x > 0.) {
        // Melt under a broken crust: the plates drift, the cracks and open places glow from red to yellow.
        let flow = vec3f(-time * .10, 0., time * .03); let p = (q + r * D * .10) * g * .62 + flow; let w = lq_warp(p * 1.1, time * .10);
        let a = lq_plates(p * 1.35 + w * 1.05 + lq_warp(p * 3.1 + 7., time * .06) * .22 + 5.); let rough = lq_many(p * 5. + w * 2., 4, px * g * 3.1);
        let open = smoothstep(-.16, .30, lq_many(p * .75 + 13. + w * .5, 3, px * g * .5) + rough * .10);
        let below = lq_sheet((q + r * D * .55) * g * .70 + 17., time * .9, px * g * .7);
        let crack = 1. - smoothstep(0., .085 + .08 * open, a.x + rough * .035); let near = exp(-max(a.x, 0.) * 9.);
        let heat = clamp(max(open * (.34 + .40 * below.x + .42 * below.y + rough * .35), crack * (.40 + .30 * below.y + .25 * below.x)) + near * .10, 0., 1.);
        let melt = mix(mix(k.body * .30, k.body, smoothstep(.15, .55, heat)), k.pale, smoothstep(.62, 1.02, heat));
        let crust = k.deep * (.20 + 1.2 * clamp(.5 + rough * 1.2, 0., 1.)) * (.7 + .6 * a.y) + k.body * near * .11;
        let core = k.own.w * (1. - smoothstep(0., .016 + px * g, a.x + rough * .02)) * smoothstep(.5, .8, heat);
        return mix(crust, melt * (.45 + .75 * heat), smoothstep(.22, .50, heat)) + vec3f(.75, .55, .35) * core;
    }
    if (k.own.y > 0.) {
        // A hole in space: clouds in two depths, stars behind and between them, threads of light that twist slowly.
        let turn = vec3f(-time * .16, time * .05, time * .04);
        let a = lq_sheet((q + r * D * 1.5) * g * .42 + 40. + turn, time * .30, px * g * .7); let b = lq_sheet((q + r * D * .7) * g * .60 + 17. + turn * 1.6, time * .55, px * g * .8);
        var c = k.deep * (.35 + .65 * a.x) + mix(k.deep, k.body, .45) * a.x * a.x * .45 + k.pale * lq_stars(q - v * D * .9 + turn * .06, -v, time, px, .048) * (1. - .75 * smoothstep(.4, 1., b.x));
        c = mix(c, k.body * .66, smoothstep(.42, .98, b.x) * .74) + mix(k.body, k.pale, .3) * b.y * b.x * .20;
        c += mix(k.body, k.pale, .55) * lq_threads((q + r * D * .45) * g * .62 + turn * 2.2, time * .55, px * g * .62, .022, .02) * .85 * smoothstep(.25, .85, b.x + .25 * a.x);
        return c + k.pale * lq_stars(q - v * D * .15 + 3.3 + turn * .10, -v, time * 1.3, px, .085) * .8;
    }
    if (k.own.z > 0.) {
        // Thick slime with cells in it: lumps with a wet light on them, dark kernels, skins between them.
        let p = (q + r * D * .12) * g * .80 + vec3f(-time * .16, 0., time * .10); let w = lq_warp(p * .8, time * .22); let u = p + w * 1.0; let h0 = lq_many(u * .95, 3, px * g * .8);
        let e = .06; let slope = vec3f(lq_many(u * .95 + vec3f(e, 0., 0.), 3, px * g * .8), lq_many(u * .95 + vec3f(0., e, 0.), 3, px * g * .8), lq_many(u * .95 + vec3f(0., 0., e), 3, px * g * .8)) - h0;
        let bump = normalize(n - (slope - n * dot(slope, n)) / e * .85); let a = lq_plates(u * 1.05 + vec3f(0., 0., time * .1)); let deep = lq_sheet((q + r * D * .8) * g * .55 + 23., time * .6, px * g * .6);
        var c = mix(k.deep, k.body * .60, smoothstep(-.35, .45, h0 + deep.x * .35 - .15)) + k.body * deep.y * .10;
        let skin = 1. - smoothstep(.0, .10 + px * g, a.x); c = mix(c, mix(k.body, k.pale, .45) * .75, skin * .42);
        c *= 1. - .62 * (1. - smoothstep(.13, .25, a.z)) * step(.35, a.y);
        c *= .72 + .42 * clamp(bump.z * .7 + .45, 0., 1.);
        let wet = pow(clamp(dot(bump, normalize(-r * .55 + vec3f(.25, 0., .80))), 0., 1.), 38.); return c + mix(k.pale, vec3f(1.), .35) * wet * .42;
    }
    // Plasma: a dark glow with fast bright threads in three depths.
    let run = vec3f(-time * .5, 0., time * .1); let a = lq_sheet((q + r * D) * g * .55 + 40., time * .5, px * g * .6);
    var c = mix(k.deep, k.body * .62, a.x * a.x) + k.body * a.y * .10;
    c += k.body * lq_threads((q + r * D * .95) * g * .62 + run + 7., time * .9, px * g * .6, .050, .10) * .95;
    c += mix(k.body, k.pale, .35) * lq_threads((q + r * D * .50) * g * .52 + run * 1.3 + 23., time * 1.2, px * g * .5, .026, .12) * 1.0;
    return c + k.pale * lq_threads((q + r * D * .10) * g * .42 + run * 1.7 + 51., time * 1.5, px * g * .4, .016, .13) * 1.45;
}
// The page's word on the border (liquid.rs `rim`) as `frame` below.
fn lq_rim(g: f32) -> f32 { let k = clamp(g * 2. - 1., 0., 1.); return .5 * k * sqrt(k); }
// q the place on the glass, n and v (to the eye) in the weapon's axes, frame: how much of the near surroundings is frame (0 to about .5 at
// the frame itself).
fn lq_glass(number: u32, q: vec3f, n: vec3f, v: vec3f, px: f32, t: f32, frame: f32) -> LqSeen {
    let k = lq_look(number); lq_mirror = k.shine; let time = t * k.speed; let g = 4. * k.fine; let nv = clamp(dot(n, v), 0., 1.);
    let r = refract(-v, n, 1. / 1.25); let D = k.depth;
    // Three depths, from the dark at the back to the front; the way is longer where one looks along the glass.
    var c = vec3f(0.);
    if (any(k.own > vec4f(0.))) { c = lq_own(k, q, r, n, v, time, px); } else {
    c = k.deep * (.55 + .5 * clamp(.5 + lq_noise((q + r * D) * 1.7 + vec3f(0., time * .1, 5.)), 0., 1.));
    let a = lq_sheet((q + r * D * 1.15) * g * .62 + 40., time * .45, px * g * .9);
    c = mix(c, k.body * .20, smoothstep(.30, 1., a.x) * .80) + k.body * a.y * a.x * .05;
    let far = lq_bubbles(q + r * D * .62 + 3.7, r, time, px, k.bubbles * .8, .018);
    c = c * (1. - .2 * far.y) + mix(k.body, k.pale, .4) * far.x * .12;
    let b = lq_sheet((q + r * D * .55) * g * .85 + 17., time * .75, px * g * .9);
    c = mix(c, k.body * .55, smoothstep(.45, 1.05, b.x) * .62) + mix(k.body, k.pale, .25) * b.y * b.x * .16;
    let d = lq_sheet((q + r * D * .10) * g + 71., time * 1.2, px * g);
    c = mix(c, mix(k.body, k.pale, .40) * .72, smoothstep(.66, 1.05, d.x) * .55) + mix(k.body, k.pale, .7) * d.y * d.x * d.x * .13;
    }
    let air = lq_bubbles(q, r, time * 1.5, px, k.bubbles, .026);
    c = c * (1. - .25 * air.y) + k.pale * air.x * .42;
    // Cold mist in front of it, thicker towards the top.
    if (k.mist > 0.) {
        let m = lq_many(q * vec3f(1.6, 2.6, 3.4) + vec3f(-time * .22, time * .05, -time * .10), 4, px * 3.4);
        c = mix(c, mix(k.body, k.pale, .72) * .55, clamp(smoothstep(-.10, 1., m + (q.z - .34) * 1.7) * k.mist, 0., 1.));
    }
    // Frost: grows from the frame, its border is made of needles.
    var ice = 0.; var veins = 0.;
    if (k.frost > 0. && frame > .015) {
        let coarse = lq_many(q * 6. + 5., 4, px * 6.); let seen = 1. - smoothstep(.25, .8, px * 60.); let needle = lq_needles(q + coarse * .012);
        ice = smoothstep(.45, 1., frame * 2.6 + coarse * .45 + (needle - .5) * .42 * seen) * k.frost * smoothstep(.015, .10, frame);
        veins = .30 + .62 * needle * seen + .18 * clamp(.5 + lq_many(q * 55., 2, px * 55.), 0., 1.);
    }
    // The glass itself: its edge is bright where one looks along it.
    c += mix(k.body, k.pale, .55) * pow(1. - nv, 3.) * .40;
    return LqSeen((c * (1. - .88 * ice) + mix(k.body, k.pale, .9) * ice * veins * .45) * k.light, ice);
}
