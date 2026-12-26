// Whole-picture steps of the big weapon change (after common.wgsl): how open a place is, its blur, the shutter, the glow, and the finished picture.
@group(1) @binding(0) var depth: texture_depth_2d;
@group(1) @binding(1) var pic: texture_2d<f32>;
@group(1) @binding(2) var other: texture_2d<f32>;
@group(1) @binding(3) var smooth_: sampler;
@vertex fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f { return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0., 1.); }

const NEAR = .05; const FAR = 12.;
fn far_of(d: f32) -> f32 { let k = FAR / (FAR - NEAR); return k * NEAR / max(k - d, 1e-5); }
fn place(p: vec2i) -> vec3f {
    let q = clamp(p, vec2i(0), vec2i(u.size.xy) - 1);
    let w = far_of(textureLoad(depth, q, 0)); let c = (vec2f(q) + .5) / u.size.xy * vec2f(2., -2.) + vec2f(-1., 1.);
    return vec3f((c + u.lens.zw) * u.lens.xy * w, -w);
}
@fragment fn fs_ao(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let p = vec2i(at.xy);
    if (textureLoad(depth, p, 0) >= 1.) { return vec4f(1.); }
    let c = place(p);
    let l = place(p - vec2i(1, 0)); let r = place(p + vec2i(1, 0)); let t = place(p - vec2i(0, 1)); let b = place(p + vec2i(0, 1));
    let x = select(r - c, c - l, abs(l.z - c.z) < abs(r.z - c.z)); let y = select(t - c, c - b, abs(b.z - c.z) < abs(t.z - c.z));
    let n = normalize(cross(x, y));
    let turn = fract(52.9829189 * fract(dot(vec2f(p & vec2i(3)), vec2f(.06711056, .00583715)) * 16.)) * 6.2831853;
    var s = 0.;
    for (var ring = 0; ring < 2; ring++) {
        let radius = select(.075, .022, ring == 0); let px = min(radius / (-c.z * u.lens.x) * u.size.x * .5, 90.);
        for (var k = 0; k < 9; k++) {
            let f = (f32(k) + .5) / 9.; let a = turn + f32(k) * 2.3999632;
            let v = place(p + vec2i(vec2f(cos(a), sin(a)) * sqrt(f) * px)) - c;
            let d2 = dot(v, v); let fall = max(1. - d2 / (radius * radius * 1.6), 0.);
            s += max(dot(n, v) / sqrt(d2 + 1e-8) - .08, 0.) * fall;
        }
    }
    return vec4f(clamp(1. - s / 18. * 2.1, .06, 1.));
}
@fragment fn fs_blur(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let p = vec2i(at.xy); let z = far_of(textureLoad(depth, p, 0)); var s = 0.; var w = 1e-4;
    for (var y = -2; y < 2; y++) { for (var x = -2; x < 2; x++) {
        let q = clamp(p + vec2i(x, y), vec2i(0), vec2i(u.size.xy) - 1);
        let k = max(1. - abs(far_of(textureLoad(depth, q, 0)) - z) * 60., 0.); s += textureLoad(pic, q, 0).r * k; w += k;
    } }
    return vec4f(s / w);
}
// What moves smears along its way: the fastest thing nearby decides how far this point looks.
@fragment fn fs_shutter(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let p = vec2i(at.xy); let last = vec2i(u.size.xy) - 1; let turn = hash1(vec3f(at.xy, 1.));
    var m = textureLoad(other, p, 0).xy; var top = dot(m, m);
    for (var k = 0; k < 16; k++) {
        let a = (f32(k) + turn) * 2.3999632; let q = clamp(p + vec2i(vec2f(cos(a), sin(a)) * sqrt((f32(k) + .5) / 16.) * u.size.x * .009), vec2i(0), last);
        let v = textureLoad(other, q, 0).xy; if (dot(v, v) > top) { top = dot(v, v); m = v; }
    }
    let here = textureLoad(pic, p, 0); if (top < .3) { return here; }
    let z = far_of(textureLoad(depth, p, 0)); let own = length(textureLoad(other, p, 0).xy);
    var c = here; var w = 1.;
    for (var k = 0; k < 14; k++) {
        let f = (f32(k) + turn) / 14. - .5; let q = clamp(p + vec2i(round(m * f)), vec2i(0), last);
        let v = length(textureLoad(other, q, 0).xy); let zq = far_of(textureLoad(depth, q, 0)); let far = length(m * f) * 2.;
        // It counts when it is in front and reaches here, or when this point itself moves over it.
        let g = max(step(zq, z + .01) * clamp(v - far + 1., 0., 1.), clamp(own - far + 1., 0., 1.) * step(z, zq + .01));
        c += textureLoad(pic, q, 0) * g; w += g;
    }
    return c / w;
}
// The glow is made at 480 points across, whatever the window is.
@fragment fn fs_bright(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let to = vec2f(textureDimensions(pic)); let size = vec2f(480., 270.); var c = vec3f(0.);
    for (var y = 0; y < 4; y++) { for (var x = 0; x < 4; x++) {
        c += min(textureSampleLevel(pic, smooth_, (floor(at.xy) + (vec2f(f32(x), f32(y)) + .5) * .25) / size, 0.).rgb, vec3f(60.));
    } }
    c /= 16.; let y = max(c.r, max(c.g, c.b)); return vec4f(min(c * clamp((y - 1.1) * .5, 0., 1.), vec3f(14.)), to.x * 0. + 1.);
}
fn along(at: vec2f, way: vec2f, s: f32) -> vec3f {
    var c = vec3f(0.); var w = 0.; let n = i32(ceil(s * 2.6)); let size = vec2f(480., 270.);
    for (var k = -n; k <= n; k++) { let g = exp(-.5 * f32(k * k) / (s * s)); c += textureSampleLevel(pic, smooth_, (at + way * f32(k)) / size, 0.).rgb * g; w += g; }
    return c / w;
}
@fragment fn fs_h1(@builtin(position) at: vec4f) -> @location(0) vec4f { return vec4f(along(at.xy, vec2f(1., 0.), 1.4), 1.); }
@fragment fn fs_v1(@builtin(position) at: vec4f) -> @location(0) vec4f { return vec4f(along(at.xy, vec2f(0., 1.), 1.4) * .10, 1.); }
@fragment fn fs_h2(@builtin(position) at: vec4f) -> @location(0) vec4f { return vec4f(along(at.xy, vec2f(1., 0.), 5.), 1.); }
@fragment fn fs_v2(@builtin(position) at: vec4f) -> @location(0) vec4f { return vec4f(along(at.xy, vec2f(0., 1.), 5.) * .075, 1.); }
@fragment fn fs_h3(@builtin(position) at: vec4f) -> @location(0) vec4f { return vec4f(along(at.xy, vec2f(1., 0.), 16.), 1.); }
@fragment fn fs_v3(@builtin(position) at: vec4f) -> @location(0) vec4f { return vec4f(along(at.xy, vec2f(0., 1.), 16.) * .06, 1.); }
// The long thin line a wide lens draws through what is very bright.
@fragment fn fs_line(@builtin(position) at: vec4f) -> @location(0) vec4f {
    var a = 0.; var wa = 0.; var b = 0.; var wb = 0.;
    for (var k = -80; k <= 80; k += 2) {
        let c = textureSampleLevel(pic, smooth_, (at.xy + vec2f(f32(k) + .5, 0.)) / vec2f(480., 270.), 0.).rgb; let y = clamp(max(c.r, max(c.g, c.b)) - 4., 0., 6.); let d = f32(k * k);
        let ga = exp(-.5 * d / 1156.); let gb = exp(-.5 * d / 81.); a += y * ga; wa += ga; b += y * gb; wb += gb;
    }
    return vec4f(vec3f(.12, .42, 1.) * (a / wa * .40 + b / wb * .10), 1.);
}
fn hash(p: vec2f) -> vec3f { var q = fract(vec3f(p.xyx) * vec3f(.1031, .1030, .0973)); q += dot(q, q.yxz + 33.33); return fract((q.xxy + q.yzz) * q.zyx); }
// Slow dust: one speck in every fourth cell or so, each column with its own speed.
fn dust(p: vec2f, t: f32) -> vec3f {
    let column = floor(p.x / 150.); let speed = 4. + 14. * hash(vec2f(column, 3.)).x;
    let q = vec2f(p.x, p.y + t * speed); let cell = floor(q / 150.); let h = hash(cell + 11.); let k = hash(cell + 47.);
    if (k.x > .55) { return vec3f(0.); }
    let r = .8 + 1.2 * k.y; let d = length(q - (cell + .1 + .8 * h.xy) * 150.);
    return clamp(r - d + .5, 0., 1.) * .10 * vec3f(.55, .78, 1.) * k.z;
}
// The film's own curve: light to the numbers of the screen.
fn film(c0: vec3f) -> vec3f {
    let c = c0 * u.card.y;
    let a = vec3f(dot(c, vec3f(.90, .08, .02)), dot(c, vec3f(.05, .90, .05)), dot(c, vec3f(.03, .09, .88))) * .72;
    let x = pow(clamp(a * (2.51 * a + .03) / (a * (2.43 * a + .59) + .14), vec3f(0.), vec3f(1.)), vec3f(1. / 2.2));
    let y = dot(x, vec3f(1. / 3.)); let z = x + (1. - y) * (1. - y) * vec3f(-.004, .002, .012) * clamp(y * 6., 0., 1.);
    return y + (z - y) * 1.08;
}
fn seen(at: vec2f, bg: vec3f) -> vec3f { let v = textureSampleLevel(pic, smooth_, at / u.size.xy, 0.); return bg * (1. - v.a) + min(v.rgb, vec3f(1.)); }
@fragment fn fs_post(@builtin(position) at: vec4f) -> @location(0) vec4f {
    // The room in the film's own 1920 x 1080 numbers, whatever the window is.
    let s = max(1920. / u.size.x, 1080. / u.size.y); let p = (at.xy - u.size.xy * .5) * s + vec2f(960., 540.);
    let g = exp(-(pow((p.x - 1190.) / 720., 2.) + pow((p.y - 470.) / 430., 2.))); let h = exp(-(pow((p.x - 1700.) / 520., 2.) + pow((p.y - 950.) / 420., 2.)));
    let bg = pow((vec3f(4., 10., 25.) + g * vec3f(12., 46., 98.) + h * vec3f(22., 12., 54.)) / 255., vec3f(2.2)) + dust(p, u.size.z);
    // Towards the rim the colours part a little, and with a jolt at the lock.
    let r = length((at.xy / u.size.xy * 2. - 1.) * vec2f(1., .72)); let k = u.more.y; let rim = clamp(r * 1.1 - .35, 0., 1.);
    let part = (1.2 + select(0., 5. * exp(-k * 9.), k >= 0.)) * rim / s;
    var c = seen(at.xy, bg);
    if (part > .3) { c = vec3f(seen(at.xy - vec2f(part, 0.), bg).r, c.g, seen(at.xy + vec2f(part, 0.), bg).b); }
    // The approved film never goes over 1 before its curve: lamps and sparks are flat and clean, without a glow round them.
    c = film(min(c, vec3f(1.)));
    c *= 1. - .42 * pow(clamp(r - .35, 0., 1.), 1.6);
    if (k >= 0.) { c += exp(-k * 16.) * vec3f(.10, .15, .20) * (1. - c); }
    let y = dot(c, vec3f(1. / 3.)); let grain = hash(floor(at.xy * s * .5) + floor(u.size.z * 60.) * 17.);
    c += (grain.x + grain.y + grain.z - 1.5) * .022 * (1. - y) * clamp(y * 8., .25, 1.);
    let q = vec2f((p.x - 260.) / 430., (p.y - 540.) / 400.);
    c = mix(c, vec3f(5., 11., 31.) / 255., exp(-pow(dot(q, q), 1.5)) * .62 * u.card.x);
    c = clamp(c + (hash(at.xy).x - .5) / 255., vec3f(0.), vec3f(1.));
    if (u.look.w > .5) { c = select(pow((c + .055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(.04045)); }
    return vec4f(c, 1.);
}
// The card: leaned plates (their four edges in points) and letters.
@group(1) @binding(4) var letters: texture_2d<f32>;
struct Mark { @location(0) p: vec2f, @location(1) uv: vec2f, @location(2) c: vec4f, @location(3) edge: vec4f }
struct MarkOut { @builtin(position) pos: vec4f, @location(0) uv: vec2f, @location(1) c: vec4f, @location(2) edge: vec4f }
@vertex fn vs_mark(i: Mark) -> MarkOut { return MarkOut(vec4f(i.p * vec2f(2., -2.) / u.size.xy + vec2f(-1., 1.), 0., 1.), i.uv, i.c, i.edge); }
@fragment fn fs_mark(i: MarkOut) -> @location(0) vec4f {
    let e = clamp(i.edge + .5, vec4f(0.), vec4f(1.)); var a = i.c.a * e.x * e.y * e.z * e.w;
    if (i.uv.x >= 0.) { a *= textureSampleLevel(letters, smooth_, i.uv, 0.).r; }
    var c = i.c.rgb; if (u.look.w > .5) { c = pow(c, vec3f(2.2)); }
    return vec4f(c, a);
}
