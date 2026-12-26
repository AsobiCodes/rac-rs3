// The big weapon change (levelup.rs): pieces of the weapon's own shape, a mechanism, a round floor, the lamps. One matrix buffer (after common.wgsl).
struct Row { x: vec4f, y: vec4f, z: vec4f }
@group(0) @binding(1) var<storage, read> rows: array<Row>;

struct In {
    @location(0) p: vec3f,
    @location(1) code: u32,
    @location(2) n: vec4f,
    @location(3) uv: vec2f,
    @location(4) seam: vec4f,
    @location(5) bend: vec4f,
}
struct Out {
    @builtin(position) pos: vec4f,
    @location(0) w: vec3f,
    @location(1) n: vec3f,
    @location(2) uv: vec2f,
    @location(3) rest: vec3f,
    @location(4) seam: vec4f,
    @location(5) @interpolate(flat) kind: u32,
    @location(6) bend: vec3f,
    // The way to the eye in the weapon's own axes; the liquid's look and light (levelup/wet.rs).
    @location(7) own: vec3f,
    @location(8) wet: f32,
    @location(9) own_n: vec3f,
}
fn put(p: vec3f, r: Row) -> vec3f { let q = vec4f(p, 1.); return vec3f(dot(r.x, q), dot(r.y, q), dot(r.z, q)); }
@vertex fn vs_main(i: In, @builtin(instance_index) k: u32) -> Out {
    let r = rows[(i.code & 0xffffu) + k];
    var o: Out;
    o.w = put(i.p, r);
    o.pos = u.vp * vec4f(o.w, 1.);
    // Bars are stretched: the normal takes the stretch the other way round.
    let a = vec3f(r.x.x, r.y.x, r.z.x); let b = vec3f(r.x.y, r.y.y, r.z.y); let c = vec3f(r.x.z, r.y.z, r.z.z);
    o.n = a * (i.n.x / max(dot(a, a), 1e-9)) + b * (i.n.y / max(dot(b, b), 1e-9)) + c * (i.n.z / max(dot(c, c), 1e-9));
    o.uv = i.uv; o.rest = i.p; o.seam = i.seam * 40.; o.kind = i.code >> 16u; o.bend = i.bend.xyz * 10.;
    let e = u.eye.xyz - o.w; o.own = vec3f(dot(a, e), dot(b, e), dot(c, e)); o.wet = i.n.w * 64.; o.own_n = i.n.xyz;
    return o;
}
@vertex fn vs_shadow0(i: In, @builtin(instance_index) k: u32) -> @builtin(position) vec4f { return u.shadow[0] * vec4f(put(i.p, rows[(i.code & 0xffffu) + k]), 1.); }
@vertex fn vs_shadow1(i: In, @builtin(instance_index) k: u32) -> @builtin(position) vec4f { return u.shadow[1] * vec4f(put(i.p, rows[(i.code & 0xffffu) + k]), 1.); }
@vertex fn vs_shadow2(i: In, @builtin(instance_index) k: u32) -> @builtin(position) vec4f { return u.shadow[2] * vec4f(put(i.p, rows[(i.code & 0xffffu) + k]), 1.); }
@vertex fn vs_shadow3(i: In, @builtin(instance_index) k: u32) -> @builtin(position) vec4f { return u.shadow[3] * vec4f(put(i.p, rows[(i.code & 0xffffu) + k]), 1.); }
// The first look: how far everything is, and how many points it moves while the film's shutter is open.
struct Seen { @builtin(position) pos: vec4f, @location(0) now: vec3f, @location(1) was: vec3f }
@vertex fn vs_depth(i: In, @builtin(instance_index) k: u32) -> Seen {
    let at = (i.code & 0xffffu) + k; let r = rows[at]; var o = rows[at + u32(u.more.x)];
    if (dot(abs(o.x) + abs(o.y) + abs(o.z), vec4f(1.)) < 1e-6) { o = r; }
    var s: Seen; s.pos = u.vp * vec4f(put(i.p, r), 1.); s.now = s.pos.xyw; s.was = (u.was * vec4f(put(i.p, o), 1.)).xyw; return s;
}
@fragment fn fs_depth(s: Seen) -> @location(0) vec4f {
    let d = (s.now.xy / s.now.z - s.was.xy / s.was.z) * vec2f(.25, -.25) * u.size.xy;
    let l = length(d); return vec4f(d * min(1., u.size.x * .02 / max(l, 1e-4)), 0., 1.);
}

@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;
@group(2) @binding(0) var sun0: texture_depth_2d;
@group(2) @binding(1) var sun1: texture_depth_2d;
@group(2) @binding(2) var cmp: sampler_comparison;
@group(2) @binding(3) var ao_map: texture_2d<f32>;
@group(2) @binding(4) var sun2: texture_depth_2d;
@group(2) @binding(5) var sun3: texture_depth_2d;

// What a place is made of before the years: colour, how much metal, how rough; the colour of bare metal under it and how much of it shows;
// hot = burnt colours beside the cuts, brush = marks of the tool, coat = clear lacquer, dirt = what the page's own hollows hold.
struct Skin { base: vec3f, metal: f32, rough: f32, bare: vec3f, wear: f32, hot: f32, bump: f32, brush: f32, coat: f32, dirt: f32, emit: vec3f, n: vec3f, ao: f32, old: f32, glass: f32 }
struct Mat { base: vec3f, rough: f32, metal: f32, emit: vec3f, n: vec3f, ao: f32, coat: f32, glass: f32 }
fn decode(c: vec3f) -> vec3f { return select(pow((c + .055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(.04045)); }
fn span(v: f32, a: f32, b: f32) -> f32 { return clamp((v - a) / (b - a), 0., 1.); }
fn skin(base: vec3f, metal: f32, rough: f32, n: vec3f) -> Skin { return Skin(base, metal, rough, vec3f(.52, .50, .47), 1., 0., .25, 0., 0., 0., vec3f(0.), n, 1., 1., 0.); }
fn brushed(base: vec3f, rough: f32, brush: f32, n: vec3f) -> Skin { var s = skin(base, 1., rough, n); s.brush = brush; return s; }
fn clean(base: vec3f, metal: f32, rough: f32, n: vec3f) -> Skin { var s = skin(base, metal, rough, n); s.old = 0.; return s; }

// The body's page: colour above, companion below (roughness, metal, glow, height). Everything with a slope is read before any branch.
struct Page { base: vec3f, p: vec4f, n: vec3f, relief: f32 }
fn page(i: Out, n0: vec3f) -> Page {
    var m: Page;
    let size = vec2f(textureDimensions(tex));
    m.base = decode(textureSample(tex, samp, i.uv).rgb);
    let low = i.uv + vec2f(0., .5);
    let p = textureSample(tex, samp, low);
    let dx = dpdx(i.uv); let dy = dpdy(i.uv);
    let hx = textureSampleGrad(tex, samp, low + dx, dx, dy).a - p.a;
    let hy = textureSampleGrad(tex, samp, low + dy, dx, dy).a - p.a;
    let px = dpdx(i.w); let py = dpdy(i.w);
    m.p = p; m.relief = p.a * 127.5 - 64.;
    // Height in texels, a texel in metres.
    let texel = (length(px) + length(py)) / max(length(dx * size) + length(dy * size), 1e-4);
    let k = 4.05 * min(texel, .002);
    let r1 = cross(py, n0); let r2 = cross(n0, px); let det = dot(px, r1);
    let g = (r1 * hx + r2 * hy) * k * sign(det);
    m.n = normalize(abs(det) * n0 - g);
    if (abs(det) < 1e-14) { m.n = n0; }
    return m;
}
// Every weapon's page in the film's own metals: greys become dark steel, strong red-orange its paint, glowing blue its glass.
fn paged(m: Page, power: f32, haze: f32) -> Skin {
    let c = m.base; let top = max(c.r, max(c.g, c.b)); let low = min(c.r, min(c.g, c.b)); let grey = 1. - smoothstep(.22, .45, (top - low) / max(top, .01));
    let y = dot(c, vec3f(.2126, .7152, .0722));
    let steel = vec3f(.913, 1., 1.11) * mix(.046, .178, smoothstep(.02, .09, y));
    let paint = clamp((c.r - 4. * c.b) / max(c.r, .02) * 2., 0., 1.) * smoothstep(.06, .2, c.r);
    let red = min(c.r * 3., .72); let strong = mix(c, vec3f(red, max(red * .208, c.g), min(c.b, red * .016)), paint);
    var s = skin(mix(strong, steel, grey), mix(.12, .65, grey), clamp(mix(mix(.40, .45, grey), m.p.r, .35), .2, .7), m.n);
    s.bare = mix(vec3f(.40, .38, .36), vec3f(.42), grey); s.hot = 1.; s.wear = mix(.7, .7, grey) * mix(.5, 1., smoothstep(.02, .10, y)); s.coat = .30 * (1. - grey);
    s.dirt = clamp(-m.relief * .02, 0., 1.); s.ao = clamp(1. + m.relief * .009, .4, 1.);
    let glow = smoothstep(.10, .35, m.p.b);
    if (glow > 0.) {
        let blue = step(c.r, c.g) * step(c.g, c.b * 1.05); let k = .10 + .90 * span(c.g, .12, .50);
        let own = c / max(top, .02); let tone = mix(own * own, mix(vec3f(0., .10, .9), vec3f(0., .62, 1.), k), blue);
        s.emit = tone * k * glow * power * 2.6 * mix(.75, 1.2, span(haze, .3, .7));
        s.base = mix(s.base, vec3f(.004, .03, .05), glow); s.metal *= 1. - glow; s.rough = mix(s.rough, .12, glow); s.old = 1. - glow; s.coat *= 1. - glow; s.ao = mix(s.ao, 1., glow); s.glass = glow;
    }
    return s;
}
fn material(i: Out, n: vec3f, front: bool, m: Page, haze: f32, rim: f32) -> Skin {
    let kind = i.kind & 15u;
    if (!front && (kind < 4u || kind == 14u)) { return brushed(vec3f(.030, .033, .038), .45, .6, n); }
    switch kind {
        case 14u: { return wet_glass(i, n, m, select(u.more.z, u.more.w, i.kind > 15u), haze); }
        case 0u: { return paged(m, select(u.more.z, u.more.w, i.kind > 15u), haze); }
        case 1u: { return skin(m.base, .25, .42, n); }
        case 2u: { // a fixed finish: colour and material from the small picture (gpu.rs `Palette`: 2 metal, 3 glowing, 4 matt), then as a page
            let t = textureSampleLevel(tex, samp, i.uv, 0.); let what = t.a * 255. / 32.; let shine = what > 2.5 && what < 3.5;
            return paged(Page(decode(t.rgb), vec4f(select(.5, .32, what < 2.5), 0., select(0., 1., shine), .5), n, 0.), select(u.more.z, u.more.w, i.kind > 15u), haze);
        }
        case 3u: {
            if (i.uv.x > .99) { // the sunk floor of a broad cut face (cut.rs `pocket`): slanting ribs
                let k = fract((i.rest.x + i.rest.z * .8 + i.rest.y * .6) * 110.); let rib = smoothstep(.30, .50, k) * (1. - smoothstep(.80, 1., k));
                var s = brushed(mix(vec3f(.040, .043, .049), vec3f(.075, .080, .089), rib), .40, .6, n); s.ao = mix(.75, 1., rib); return s;
            }
            var s = brushed(vec3f(.085, .09, .10), .36, 1.2, n); s.bump = .6; s.hot = .6; return s;
        }
        case 4u: { return brushed(vec3f(.42, .43, .45), .27, .6, n); }
        case 5u: { return brushed(vec3f(.060, .065, .072), .38, .4, n); }
        case 6u: { return brushed(vec3f(.50, .24, .06), .30, .4, n); }
        case 7u: { // a wheel of the works with a cold light: steel outside, lit only on its faces and in its hollow, never burnt out
            var s = brushed(vec3f(.36, .37, .39), .30, .8, n); let lit = 1. - smoothstep(.25, .6, rim);
            s.base *= 1. - .5 * lit; s.emit = vec3f(.02, .22, 1.) * min(.12 + 4. * u.size.w, .5) * lit; return s;
        }
        case 8u: { var s = skin(vec3f(.16, .016, .010), 0., .45, n); return s; }
        case 9u: { var s = brushed(vec3f(.62, .63, .65), .13, 0., n); s.bump = .05; return s; }
        case 10u: { var s = brushed(vec3f(.115, .123, .137), .46, .4, n); s.metal = .5; return s; }
        case 11u: { var s = skin(vec3f(.60, .118, .008), .1, .36, n); s.coat = .3; return s; }
        case 12u: { var s = clean(vec3f(1., .16, .02), 0., .5, n); s.emit = vec3f(1., .16, .02) * 9. * max(.5 + .5 * smoothstep(.42, .60, u.size.z) - .96 * smoothstep(.80, .90, u.size.z), .04); return s; }
        case 13u: { // the inside of a plate (inner.rs): skin, ribs, brass, three wires
            switch u32(i.uv.x + .5) {
                case 0u: { return brushed(vec3f(.030, .033, .038), .45, .6, n); }
                case 1u: { return brushed(vec3f(.13, .135, .145), .34, .8, n); }
                case 2u: { return skin(vec3f(.42, .22, .07), 1., .28, n); }
                case 3u: { return skin(vec3f(.22, .018, .010), 0., .45, n); }
                case 4u: { return skin(vec3f(.012, .013, .015), 0., .45, n); }
                default: { return skin(vec3f(.30, .16, .012), 0., .45, n); }
            }
        }
        default: { return floor_of(i, n); }
    }
}
// A lit window with a liquid behind it (viewer/liquid.rs). Where its page does not glow is frame.
fn wet_frame(uv: vec2f, wide: f32) -> f32 {
    let size = vec2f(textureDimensions(tex)); var s = 0.;
    for (var k = 0; k < 24; k++) {
        let a = f32(k) * 2.3999632; let far = wide * sqrt((f32(k) + .5) / 24.); let at = uv + vec2f(cos(a), sin(a) * .5) * far;
        s += 1. - smoothstep(.10, .35, textureSampleLevel(tex, samp, vec2f(at.x, clamp(at.y, 0., .5) + .5), max(log2(far * size.x * .25), 0.)).b);
    }
    return s / 24.;
}
fn wet_glass(i: Out, n: vec3f, m: Page, power: f32, haze: f32) -> Skin {
    let q = i.bend * .1; let glass = smoothstep(.10, .35, m.p.b);
    let px = max(length(dpdx(q)), length(dpdy(q))); let page = max(length(dpdx(i.uv)), length(dpdy(i.uv)));
    let l = lq_glass(u32(i.wet + .01), q, normalize(i.own_n), normalize(i.own), px, u.size.z + 3., max(wet_frame(i.uv, clamp(page / max(px, 1e-6) * .13, .0005, .10)), lq_rim(m.p.g)));
    var s = clean(mix(vec3f(.002, .008, .014), vec3f(.50, .66, .74), l.frost), 0., mix(.07, .55, l.frost), n);
    s.emit = l.light * power + lq_shine(n, normalize(u.eye.xyz - i.w), l.frost, px); s.coat = (1. - l.frost) * lq_coat();
    if (glass > .99) { return s; }
    var o = paged(m, power, haze); o.emit = mix(o.emit * 0., s.emit, glass); o.base = mix(o.base, s.base, glass); o.metal *= 1. - glass; o.rough = mix(o.rough, s.rough, glass);
    o.old *= 1. - glass; o.coat = mix(o.coat, s.coat, glass);
    return o;
}
// Years of use, fixed to the part's own place at rest (centimetres): stains, scratches in two directions, bare metal on the edges and in
// chips, oil and dirt in the hollows, burnt colours beside the cuts. The film's recipe (our own tool `surface`).
struct Years { big: f32, mid: f32, fine: f32, scratch: f32, oil: f32, brush: f32 }
fn years(p: vec3f, px: f32) -> Years {
    var y: Years;
    y.big = many(p * .22, 5, .6, px * .22); y.mid = many(p * 1.3 + 5., 7, .65, px * 1.3); y.fine = many(p * 7. + 9., 4, .6, px * 7.);
    let a = vec3f(dot(p, vec3f(.766, -.527, .368)), dot(p, vec3f(.532, .840, .096)), dot(p, vec3f(-.359, .122, .925)));
    let b = vec3f(dot(p, vec3f(.862, -.379, -.337)), dot(p, vec3f(-.199, .359, -.912)), dot(p, vec3f(.467, .853, .234)));
    let s1 = many(a * vec3f(.8, 14.4, 14.4), 3, .5, px * 5.); let s2 = many(b * vec3f(12., .6, 12.) + 31., 3, .5, px * 5.);
    y.scratch = max(span(s1, .70, .735), span(s2, .70, .735)) * mix(.1, 1., span(y.big, .40, .62));
    y.oil = span(many(p * vec3f(.5, .5, .175) + 3., 5, .7, px * .5), .54, .68) * .75;
    y.brush = many(p * vec3f(.5, 28., 28.) + 7., 3, .5, px * 14.);
    return y;
}
fn aged(s: Skin, y: Years, bend: vec3f, seam: f32, px: f32) -> Mat {
    var m = Mat(s.base, s.rough, s.metal, s.emit, s.n, s.ao, s.coat, s.glass);
    if (s.old <= 0.) { return m; }
    let edge = vec3f(1.) - smoothstep(vec3f(.02), vec3f(max(.10, 1.5 * px)), max(bend, vec3f(0.)) + step(bend, vec3f(0.)) * 9.); let out = max(edge.x, max(edge.y, edge.z));
    let deep = vec3f(1.) - smoothstep(vec3f(0.), vec3f(.35), max(-bend, vec3f(0.)) + step(vec3f(0.), bend) * 9.); let hollow = max(deep.x, max(deep.y, deep.z));
    let w = min(out * span(y.mid, .36, .58) * s.wear + span(out, .02, .4) * span(y.fine, .58, .66) * .7 * s.wear, 1.);
    let dirt = min(max(s.dirt, hollow * .6) + y.oil * .75, 1.);
    var c = s.base * mix(.72, 1.18, span(y.mid, .3, .7));
    c = mix(c, s.base * .22 + .002, dirt);
    c = mix(c, select(min(s.base * 1.5 + .02, vec3f(1.)), min(s.bare * 1.6 + .12, vec3f(1.)), s.metal > .5), y.scratch * .55);
    c = mix(c, s.bare, w);
    let burn = span(seam, 1.1, 0.) * span(y.mid, .35, .6) * .55 * s.hot;
    c = mix(c, mix(vec3f(.10, .05, .16), vec3f(.30, .13, .035), span(seam, .15, .6)), burn);
    m.base = mix(m.base, c, s.old); m.metal = max(s.metal, w * s.old);
    let r = mix(max(s.rough - .13, .12), s.rough + .10, span(y.big, .3, .7)) + (y.fine - .5) * .25 - y.oil * .16 + y.scratch * .12;
    m.rough = mix(s.rough, max(r, .10), s.old);
    return m;
}
fn albedo_of(m: Mat) -> vec3f { return m.base * (1. - .6 * m.metal) + .02; }
fn band(r: f32, a: f32, b: f32, w: f32) -> f32 { return clamp((r - a) / w + .5, 0., 1.) * clamp((b - r) / w + .5, 0., 1.); }
fn floor_of(i: Out, n: vec3f) -> Skin {
    let r = length(i.w.xy - vec2f(.42, 0.)); let w = u.eye.w * 2. / u.size.x * distance(i.w, u.eye.xyz) * 1.3 / max(abs(normalize(u.eye.xyz - i.w).z), .12);
    var m = clean(vec3f(.005, .010, .022), .35, .38, n);
    if (n.z > .5) {
        let a = max(band(r, .885, .90, w), band(r, .55, .56, w)); let b = max(band(r, .74, .744, w) * min(.004 / w, 1.), band(r, .30, .303, w) * min(.003 / w, 1.));
        m.emit = vec3f(.02, .42, 1.) * 2.2 * a + vec3f(.02, .25, .9) * .8 * b;
    }
    return m;
}

fn shadow(map: texture_depth_2d, k: u32, w: vec3f, n: vec3f, soft: f32) -> f32 {
    let c = u.shadow[k] * vec4f(w + n * .003, 1.);
    let p = c.xyz / c.w; let uv = p.xy * vec2f(.5, -.5) + .5;
    if (any(uv < vec2f(0.)) || any(uv > vec2f(1.))) { return 1.; }
    // The rim lamp is one and a half metres wide: its shadows are soft.
    let turn = hash1(w * 911.) * 6.2831853; let wide = array<f32, 4>(7., 26., 22., 26.)[k] / 2048. * select(soft, 1., k == 0u); var s = 0.;
    for (var i = 0; i < 25; i++) {
        let a = turn + f32(i) * 2.3999632;
        s += textureSampleCompareLevel(map, cmp, uv + vec2f(cos(a), sin(a)) * sqrt((f32(i) + .5) / 25.) * wide, p.z - select(.0016, .0004, k == 0u));
    }
    return s / 25.;
}
// The share of a rectangle's light that falls on a flat place (Lambert's sum over its edges).
fn edge(a: vec3f, b: vec3f) -> vec3f {
    let c = clamp(dot(a, b), -.9999, .9999); let x = cross(a, b);
    return x * (acos(c) / max(length(x), 1e-6));
}
fn flat_share(l: Lamp, w: vec3f, n: vec3f) -> f32 {
    let o = l.at.xyz - w;
    let a = normalize(o - l.x.xyz - l.y.xyz); let b = normalize(o + l.x.xyz - l.y.xyz); let c = normalize(o + l.x.xyz + l.y.xyz); let d = normalize(o - l.x.xyz + l.y.xyz);
    let f = (edge(a, b) + edge(b, c) + edge(c, d) + edge(d, a)) / 6.2831853;
    // A lamp partly below the horizon: the size of the vector and its height tell how much is left (sphere of the same size).
    let e = length(f); if (dot(f, normalize(o)) < 0.) { let g = -f; return clip_share(e, dot(g, n) / max(e, 1e-6)); }
    return clip_share(e, dot(f, n) / max(e, 1e-6));
}
fn clip_share(e: f32, z: f32) -> f32 { return max((e * e + z * e) / (e + 1.), 0.); }
fn ggx(n: vec3f, v: vec3f, l: vec3f, a: f32, f0: vec3f) -> vec3f {
    let h = normalize(l + v); let nh = max(dot(n, h), 0.); let nl = max(dot(n, l), 0.); let nv = max(dot(n, v), 1e-3); let vh = max(dot(v, h), 0.);
    let a2 = a * a; let d = nh * nh * (a2 - 1.) + 1.;
    let g = .5 / max(nl * sqrt(nv * nv * (1. - a2) + a2) + nv * sqrt(nl * nl * (1. - a2) + a2), 1e-5);
    return (f0 + (1. - f0) * pow(1. - vh, 5.)) * (a2 / (3.14159265 * d * d) * g * nl);
}
fn lamp_light(l: Lamp, w: vec3f, m: Mat, v: vec3f, f0: vec3f, albedo: vec3f) -> vec3f {
    let front = normalize(cross(l.x.xyz, l.y.xyz)); // out of the lamp's back
    let a = m.rough * m.rough;
    if (l.at.w > .5) {
        let o = l.at.xyz - w; let d2 = dot(o, o); let d = o / sqrt(d2); let more = .1 / (2. * sqrt(d2)); let wide = min(a + more, 1.);
        let cone = smoothstep(.9744, .9800, dot(d, front)); let k = a / wide;
        var c = albedo / 3.14159265 * max(dot(m.n, d), 0.) + ggx(m.n, v, d, wide, f0);
        if (m.coat > 0.) { c = c * (1. - .04 * m.coat) + ggx(m.n, v, d, .0256 + more, vec3f(.04)) * m.coat; }
        return c * l.c.rgb * cone / d2;
    }
    if (dot(w - l.at.xyz, front) > 0.) { return vec3f(0.); }
    var c = albedo * flat_share(l, w, m.n);
    // The mirror light: the lamp in pieces, each as wide in the shine as it stands in the sky.
    let long = length(l.x.xyz) > length(l.y.xyz); let ax = select(l.y.xyz, l.x.xyz, long); let ay = select(l.x.xyz, l.y.xyz, long);
    let area = 4. * length(ax) * length(ay) / 8.; var s = vec3f(0.); var t = vec3f(0.);
    for (var k = 0; k < 8; k++) {
        let o = l.at.xyz + ax * ((f32(k) + .5) / 4. - 1.) - w; let d2 = dot(o, o); let d = o / sqrt(d2); let part = area * max(dot(d, front), 0.) / d2;
        let more = .5 * (length(ax) / 8. + length(ay) * .5) / sqrt(d2);
        s += ggx(m.n, v, d, min(a + more, 1.), f0) * part;
        if (m.coat > 0.) { t += ggx(m.n, v, d, .0256 + more, vec3f(.04)) * part; }
    }
    // A window is flat glass: a wide lamp is a thin line in it, not a patch.
    return ((c + s * (1. - .75 * m.glass)) * (1. - .04 * m.coat) + t * m.coat) * l.c.rgb;
}
fn sky(z: f32) -> vec3f {
    let k = max(z, 0.);
    if (k < .35) { return mix(vec3f(.012, .020, .040), vec3f(.030, .045, .080), k / .35) * .8; }
    return mix(vec3f(.030, .045, .080), vec3f(.26, .34, .48), min((k - .35) / .65, 1.)) * .8;
}
fn around(n: vec3f, rough: f32) -> vec3f {
    let wide = mix(sky(n.z), (sky(n.z) + sky(n.z + .45) + sky(n.z - .45) + sky(n.z * .5 + .1)) * .25, smoothstep(.05, .5, rough));
    return wide;
}
@fragment fn fs_main(i: Out, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    var n = normalize(i.n); if (!front) { n = -n; }
    let px = length(fwidth(i.w)) * 60.; let kind = i.kind & 15u;
    let paper = page(i, n); let rest = i.rest * 100.; let rx = dpdx(rest); let ry = dpdy(rest); let fine = max(length(rx), length(ry));
    var y = Years(.5, .5, .5, 0., 0., .5);
    if (kind != 15u) { y = years(rest, fine); }
    // How far a face of the works looks away from its own axis (x).
    var flat = cross(rx, ry); if (dot(cross(dpdx(i.w), dpdy(i.w)), n) < 0.) { flat = -flat; }
    let rim = dot(flat.yz, rest.yz) / max(length(flat) * length(rest.yz), 1e-9);
    var sk = material(i, n, front, paper, many(rest * .9, 5, .6, fine * .9), rim);
    // A shaft's flat end is dark turned steel, no mirror: it would throw the lamps back as a white disc.
    if (kind >= 4u && kind <= 11u && kind != 8u) {
        let end = smoothstep(.80, .95, abs(flat.x) / max(length(flat), 1e-9));
        sk.base = mix(sk.base, vec3f(.045, .049, .056), end); sk.metal = mix(sk.metal, 1., end); sk.rough = mix(sk.rough, .55, end); sk.coat *= 1. - end; sk.wear *= 1. - end; sk.emit *= 1. - .95 * end; // its cold light shines in the hollow only
    }
    let seam = min(min(abs(i.seam.x), abs(i.seam.y)), min(abs(i.seam.z), abs(i.seam.w)));
    var m = aged(sk, y, i.bend, seam, px);
    // The same marks in the light: a height in units of .9 mm (never steeper than the picture can show).
    let high = y.fine * .25 - y.scratch * .5 + (y.brush) * sk.brush;
    let wx = dpdx(i.w); let wy = dpdy(i.w); let r1 = cross(wy, n); let r2 = cross(n, wx); let det = dot(wx, r1);
    let g = (r1 * dpdx(high) + r2 * dpdy(high)) * .0009 * sign(det) * sk.old;
    if (abs(det) > 1e-14) { m.n = normalize(mix(m.n, normalize(abs(det) * m.n - g), sk.bump)); }
    let v = normalize(u.eye.xyz - i.w);
    let seen = pow(textureLoad(ao_map, vec2i(i.pos.xy), 0).r, .7) * m.ao;
    let f0 = mix(vec3f(.04), m.base, m.metal); let albedo = m.base * (1. - m.metal);
    // The floor lies far below what shades it: the wide lamps leave only a breath of a shadow there.
    let soft = select(1., 5., kind == 15u);
    var sun = array<f32, 5>(shadow(sun0, 0u, i.w, n, soft), shadow(sun1, 1u, i.w, n, soft), shadow(sun2, 2u, i.w, n, soft), shadow(sun3, 3u, i.w, n, soft), 1.);
    var c = vec3f(0.);
    for (var k = 0u; k < 5u; k++) { c += lamp_light(u.lamp[k], i.w, m, v, f0, albedo) * sun[k] * select(mix(1., seen, .5), seen, k == 4u) * select(1., .03, kind == 15u && k == 2u); }
    // These small lights cast no shadow: the weapon above would hide most of their mirror picture in the floor.
    let shine = select(1., .15, kind == 15u); var hit = vec3f(0.);
    for (var k = 0u; k < 12u; k++) {
        var at: vec4f; var tone = vec3f(.22, .62, 1.);
        if (k < 4u) { at = u.core[k]; } else { at = u.hot[k - 4u]; tone = vec3f(1., .50, .16); if (k == 10u) { tone = vec3f(1., .36, .08); } if (k == 11u) { tone = vec3f(.55, .80, 1.); } }
        if (at.w < 1e-4) { continue; }
        let d = at.xyz - i.w; let d2 = max(dot(d, d), select(select(.0004, .008, k < 4u), .04, k == 10u)); let l = d / sqrt(d2); // the works' own glow lies beside a skin at times: never a spot there
        let got = (albedo / 3.14159265 * max(dot(m.n, l), 0.) + ggx(m.n, v, l, max(m.rough * m.rough, .05), f0) * shine) * tone * at.w / (12.566371 * d2) * seen;
        if (k < 4u || k > 9u) { c += got; } else { hit += got; }
    }
    // Many hits close to one skin: warm and bright, never a white hole in the picture.
    c += hit / (1. + max(hit.r, max(hit.g, hit.b)) * u.look.y / 1.5);
    let nv = max(dot(m.n, v), 0.); let q = m.rough * vec4f(-1., -.0275, -.572, .022) + vec4f(1., .0425, 1.04, -.04);
    let a004 = min(q.x * q.x, exp2(-9.28 * nv)) * q.x + q.y; let ab = vec2f(-1.04, 1.04) * a004 + q.zw;
    c += (albedo * around(m.n, 1.) + (f0 * ab.x + ab.y) * around(reflect(-v, m.n), m.rough)) * seen;
    // The cut lines glow while the weapon is open: centimetres to the nearest one, never thinner than the picture can show.
    var glow = vec3f(0.);
    if (kind < 3u) {
        let fat = max(px, 1e-4); let line = 1. - smoothstep(.02, max(.17, 1.6 * fat), seam); let patchy = mix(.05, 1., span(many(rest * .35, 4, .6, 0.), .38, .60));
        glow = vec3f(1., .20, .025) * u.look.x * line * patchy * min(1., .17 / max(fat, .02));
    }
    // The liquid's light on the frame around it.
    if (kind < 3u && i.wet > 0.) { let k = lq_look(u32(i.wet)); glow += albedo_of(m) * mix(k.body, k.pale, .3) * k.light * 3.5 * fract(i.wet) * select(u.more.z, u.more.w, i.kind > 15u); }
    return vec4f(c * u.look.y + m.emit + glow, 1.);
}
