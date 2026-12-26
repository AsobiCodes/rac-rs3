//DUAL enable dual_source_blending;
// The console's pixel pipeline at N samples per PS2 pixel (gsfine/mod.rs). Colours are the GS's own 0..255 numbers; a sample lies at
// PS2 position i / N, so at N = 1 it is the PS2's pixel.
struct P {
    size: vec2<f32>,      // target, in PS2 pixels
    n: f32,               // samples per PS2 pixel
    flags: u32,           // 1 texture, 2 fog, 4 TCC, 8 PABE, 16 FBA, 32 16-bit frame, 64 24-bit frame, 128 alpha 0 out, 256 linear when magnified, 512 linear when minified, 1024 blend, 2048 DATE, 4096 DATM, 8192 COLCLAMP, 16384 alpha never filtered, 32768 texel = pixel + snap, 65536 filter between whole PS2 pixels
    tsize: vec2<f32>,     // texture, in texels
    kind: u32,            // 0 decoded texture, 1 a target's colour, 2 a target's alpha as palette index (bits 8.. shift, 12.. mask)
    wrap: u32,            // WMS | WMT << 2
    region: vec4<i32>,    // MINU MAXU MINV MAXV
    off: vec2<i32>,       // kind 1, 2: where the texture starts in that target (PS2 pixels)
    tfx: u32,
    texa: u32,            // TA0 | TA1 << 8 | AEM << 16 | texel format << 24 (1: 24-bit, 2: 16-bit)
    fog: vec3<f32>,
    test: u32,            // ATST | AREF << 8 | pick << 16
    blend: u32,           // A | B << 2 | C << 4 | D << 6 | FIX << 8
    mask: u32,            // FBMSK
    lod: vec2<f32>,       // K, 2^L (0: fixed)
    mip: u32,             // MXL | MMIN << 4 | levels that show the same picture as the next one << 8
    clut: u32,            // first palette entry
    snap: vec2<i32>,
};
@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var pal: texture_2d<f32>;
@group(0) @binding(3) var under: texture_2d<f32>;

override CUT: bool = false;
override READ: bool = false;
override MIX: u32 = 0u;

struct V {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(linear) stq: vec3<f32>,
    @location(1) @interpolate(linear) col: vec4<f32>,
    @location(2) @interpolate(linear) fog: f32,
};

@vertex
fn vs(@location(0) xyz: vec3<f32>, @location(1) stq: vec3<f32>, @location(2) col: vec4<f32>, @location(3) fog: f32) -> V {
    var o: V;
    // PS2 position x is sample x * N, whose centre lies half a sample further.
    let a = (xyz.xy * p.n + 0.5) / (p.size * p.n);
    o.pos = vec4(a.x * 2.0 - 1.0, 1.0 - a.y * 2.0, xyz.z, 1.0);
    o.stq = stq;
    o.col = col * 255.0;
    o.fog = fog;
    return o;
}

fn wrap1(m: u32, c: i32, size: i32, lo: i32, hi: i32) -> i32 {
    switch m {
        case 0u: { return c & (size - 1); }
        case 1u: { return clamp(c, 0, size - 1); }
        case 2u: { return max(min(max(c, lo), hi), 0); }
        default: { return (c & lo) | hi; }
    }
}

fn texel(c: vec2<i32>, level: i32) -> vec4<f32> {
    if (p.kind == 0u) {
        let s = max(vec2<i32>(p.tsize) >> vec2(u32(level)), vec2(1));
        var r = p.region;
        if ((p.wrap & 3u) == 2u) { r.x = r.x >> u32(level); r.y = r.y >> u32(level); }
        if ((p.wrap >> 2u) == 2u) { r.z = r.z >> u32(level); r.w = r.w >> u32(level); }
        let x = wrap1(p.wrap & 3u, c.x, s.x, r.x, r.y);
        let y = wrap1(p.wrap >> 2u, c.y, s.y, r.z, r.w);
        return floor(textureLoad(tex, vec2(x, y), level) * 255.0 + 0.5);
    }
    // A target: c counts samples.
    let n = i32(p.n);
    let whole = vec2(c.x + 4096 * n, c.y + 4096 * n) / n - 4096;
    let part = c - whole * n;
    let s = vec2<i32>(p.tsize);
    var x = c.x;
    var y = c.y;
    let mx = p.wrap & 3u;
    let my = p.wrap >> 2u;
    if (mx == 1u) { x = clamp(x, 0, s.x * n - 1); }
    else if (mx == 2u) { x = clamp(x, p.region.x * n, p.region.y * n + n - 1); }
    else { x = wrap1(mx, whole.x, s.x, p.region.x, p.region.y) * n + part.x; }
    if (my == 1u) { y = clamp(y, 0, s.y * n - 1); }
    else if (my == 2u) { y = clamp(y, p.region.z * n, p.region.w * n + n - 1); }
    else { y = wrap1(my, whole.y, s.y, p.region.z, p.region.w) * n + part.y; }
    if ((p.flags & 65536u) != 0u) { x = x / n * n; y = y / n * n; }
    let at = clamp(vec2(x, y) + p.off * n, vec2(0), vec2<i32>(textureDimensions(tex)) - 1);
    var t = floor(textureLoad(tex, at, 0) * 255.0 + 0.5);
    if (p.kind != 1u) {
        let i = (u32(t.a) >> ((p.kind >> 8u) & 15u)) & (p.kind >> 12u);
        return floor(textureLoad(pal, vec2(i32(i + p.clut), 0), 0) * 255.0 + 0.5);
    }
    let fmt = p.texa >> 24u;
    if (fmt != 0u) {
        var a = f32(p.texa & 255u);
        if (fmt == 2u && t.a >= 128.0) { a = f32((p.texa >> 8u) & 255u); }
        else if ((p.texa & 0x10000u) != 0u && all(t.rgb == vec3(0.0))) { a = 0.0; }
        t.a = a;
        if (fmt == 2u) { t = vec4(floor(t.rgb / 8.0) * 8.0, a); }
    }
    return t;
}

fn level(uv: vec2<f32>, l: i32, smooth_: bool) -> vec4<f32> {
    var at = uv / f32(1u << u32(l));
    var steps = 256.0;
    if (p.n <= 1.0) { steps = 16.0; }
    if (p.kind != 0u) {
        if (smooth_ && (p.flags & 65536u) != 0u) {
            at = at - 0.5;
            let i = vec2<i32>(floor(at));
            let f = at - floor(at);
            let n = i32(p.n);
            return floor(mix(mix(texel(i * n, 0), texel((i + vec2(1, 0)) * n, 0), f.x), mix(texel((i + vec2(0, 1)) * n, 0), texel((i + vec2(1, 1)) * n, 0), f.x), f.y) + 0.002);
        }
        // Position 0.5 is the middle of the PS2 texel, which a target holds at sample 0.
        if (smooth_) { at = at - 0.5; }
        at = at * p.n;
        if (!smooth_) { return texel(vec2<i32>(floor(at + 0.002)), 0); }
        at = at + 0.001;
    } else {
        if (!smooth_) { return texel(vec2<i32>(floor(at)), l); }
        at = at - 0.5;
    }
    let b = floor(at);
    let f = floor((at - b) * steps) / steps;
    let i = vec2<i32>(b);
    let t0 = mix(texel(i, l), texel(i + vec2(1, 0), l), f.x);
    let t1 = mix(texel(i + vec2(0, 1), l), texel(i + vec2(1, 1), l), f.x);
    let t = floor(mix(t0, t1, f.y) + 0.002);
    // A frame's alpha byte may be palette numbers: what lies between two of them is a colour of its own.
    if ((p.flags & 16384u) != 0u) { return vec4(t.rgb, texel(vec2<i32>(floor(uv)), l).a); }
    return t;
}

fn sample_tex(stq: vec3<f32>, pos: vec2<f32>) -> vec4<f32> {
    if ((p.flags & 32768u) != 0u) { return texel(vec2<i32>(pos) + p.snap * i32(p.n), 0); }
    var q = stq.z;
    if (q == 0.0) { q = 1.0; }
    let uv = clamp(stq.xy / q, vec2(-65536.0), vec2(65536.0));
    let mag = (p.flags & 256u) != 0u;
    let mxl = p.mip & 15u;
    let mmin = (p.mip >> 4u) & 7u;
    var lod = p.lod.x;
    if (p.lod.y > 0.0) { lod = lod - log2(max(abs(q), 1e-30)) * p.lod.y; }
    // Level, share of the next one, filter; read in one place (each call of `level` costs the driver a lot of time to build).
    var at = 0u;
    var share = 0.0;
    var lin = mag;
    if (lod > 0.0) {
        lin = (p.flags & 512u) != 0u;
        if (mmin >= 2u && mxl != 0u) {
            // A finer picture shows a finer level: the PS2 chose for pixels N times as wide. From the PS2's level down to the finer
            // one, as far as the levels hold the same picture (tex.rs `links`).
            let near = mmin == 2u || mmin == 4u;
            let up = select(0.0, 0.5, near);
            let theirs = min(lod, 16.0);
            let fine = clamp(lod - log2(p.n), 0.0, 16.0);
            let own = min(u32(theirs + up), mxl);
            let want = min(u32(fine + up), mxl);
            at = own;
            while (at > want && ((p.mip >> (7u + at)) & 1u) != 0u) { at = at - 1u; }
            if (!near && at < mxl) {
                if (at == want) { share = fract(fine); }
                else if (at == own) { share = fract(theirs); }
            }
        }
    }
    var t = level(uv, i32(at), lin);
    if (share > 0.0) { t = floor(mix(t, level(uv, i32(at) + 1, lin), share) + 0.002); }
    return t;
}

fn passes_test(a: f32) -> bool {
    let r = f32((p.test >> 8u) & 255u);
    switch p.test & 7u {
        case 0u: { return false; }
        case 1u: { return true; }
        case 2u: { return a < r; }
        case 3u: { return a <= r; }
        case 4u: { return a == r; }
        case 5u: { return a >= r; }
        case 6u: { return a > r; }
        default: { return a != r; }
    }
}

// The pixel before blending.
fn shade(v: V) -> vec4<f32> {
    var c = floor(clamp(v.col, vec4(0.0), vec4(255.0)) + 0.01);
    if ((p.flags & 1u) != 0u) {
        let t = sample_tex(v.stq, v.pos.xy);
        let tcc = (p.flags & 4u) != 0u;
        switch p.tfx {
            case 0u: {
                let m = min(floor(t * c / 128.0), vec4(255.0));
                c = vec4(m.rgb, select(c.a, m.a, tcc));
            }
            case 1u: { c = vec4(t.rgb, select(c.a, t.a, tcc)); }
            case 2u: { c = vec4(min(floor(t.rgb * c.rgb / 128.0) + c.a, vec3(255.0)), select(c.a, min(t.a + c.a, 255.0), tcc)); }
            default: { c = vec4(min(floor(t.rgb * c.rgb / 128.0) + c.a, vec3(255.0)), select(c.a, t.a, tcc)); }
        }
    }
    if ((p.flags & 2u) != 0u) {
        let f = floor(v.fog + 0.01);
        c = vec4(floor((c.rgb * f + p.fog * (255.0 - f)) / 256.0), c.a);
    }
    return c;
}

fn alpha_out(a: f32) -> f32 {
    var x = a;
    if ((p.flags & 16u) != 0u && x < 128.0) { x = x + 128.0; }
    if ((p.flags & 32u) != 0u) { x = select(0.0, 128.0, x >= 128.0); }
    if ((p.flags & 128u) != 0u) { x = 0.0; }
    return x / 255.0;
}

fn pick(s: u32, c: vec3<f32>, d: vec3<f32>) -> vec3<f32> {
    if (s == 0u) { return c; }
    if (s == 1u) { return d; }
    return vec3(0.0);
}

fn factor(a: f32, da: f32) -> f32 {
    let k = (p.blend >> 4u) & 3u;
    if (k == 0u) { return a; }
    if (k == 1u) { return da; }
    return f32((p.blend >> 8u) & 255u);
}

fn narrow(c: vec3<f32>) -> vec3<f32> {
    if ((p.flags & 32u) != 0u) { return floor(c / 8.0) * 8.0; }
    return c;
}

fn cut(c: vec4<f32>) -> bool {
    let w = (p.test >> 16u) & 3u;
    return CUT && w != 0u && passes_test(c.a) != (w == 1u);
}

// The whole blend here, on a copy of the target.
fn read_under(v: V, c: vec4<f32>) -> vec4<f32> {
    let d = floor(textureLoad(under, vec2<i32>(v.pos.xy), 0) * 255.0 + 0.5);
    var da = d.a;
    if ((p.flags & 64u) != 0u) { da = 128.0; }
    if ((p.flags & 2048u) != 0u && (p.flags & 64u) == 0u && (da >= 128.0) != ((p.flags & 4096u) != 0u)) { discard; }
    var o = c.rgb;
    if ((p.flags & 1024u) != 0u && !((p.flags & 8u) != 0u && c.a < 128.0)) {
        o = floor((pick(p.blend & 3u, c.rgb, d.rgb) - pick((p.blend >> 2u) & 3u, c.rgb, d.rgb)) * factor(c.a, da) / 128.0) + pick((p.blend >> 6u) & 3u, c.rgb, d.rgb);
        if ((p.flags & 8192u) != 0u) { o = clamp(o, vec3(0.0), vec3(255.0)); }
        else { o = o - floor(o / 256.0) * 256.0; }
    }
    let w = vec4<u32>(vec4(narrow(o), floor(alpha_out(c.a) * 255.0 + 0.5)));
    let m = vec4(p.mask & 255u, (p.mask >> 8u) & 255u, (p.mask >> 16u) & 255u, p.mask >> 24u);
    return vec4<f32>((w & ~m) | (vec4<u32>(d) & m)) / 255.0;
}

@fragment
fn fs(v: V) -> @location(0) vec4<f32> {
    let c = shade(v);
    if (cut(c)) { discard; }
    if (READ) { return read_under(v, c); }
    return vec4(narrow(c.rgb) / 255.0, alpha_out(c.a));
}

//BEGIN_DUAL
struct Two {
    @location(0) @blend_src(0) a: vec4<f32>,
    @location(0) @blend_src(1) b: vec4<f32>,
};

@fragment
fn fs2(v: V) -> Two {
    let c = shade(v);
    if (cut(c)) { discard; }
    let k = factor(c.a, 128.0) / 128.0;
    let is = vec4(f32((p.blend & 3u) == 0u) - f32(((p.blend >> 2u) & 3u) == 0u), f32((p.blend & 3u) == 1u) - f32(((p.blend >> 2u) & 3u) == 1u),
        f32(((p.blend >> 6u) & 3u) == 0u), f32(((p.blend >> 6u) & 3u) == 1u));
    var ks = is.x * k + is.z;
    var kd = is.y * k + is.w;
    if ((p.flags & 8u) != 0u && c.a < 128.0) { ks = 1.0; kd = 0.0; }
    var o: Two;
    // The GS cuts the fraction off, the card rounds: somewhat under half a step less (0.45 and more came out 1 too low on an RTX 50).
    let low = 0.36 / 255.0;
    var a = vec3(0.0);
    if (MIX == 1u) { a = max(c.rgb * max(ks, 0.0) / 255.0 - low, vec3(0.0)); }
    else if (MIX == 2u) { a = max(c.rgb * max(ks, 0.0) / 255.0 - low, vec3(0.0)); kd = -kd; }
    else if (MIX == 3u) { a = c.rgb * abs(ks) / 255.0 + low * f32(ks != 0.0); }
    else { a = vec3(clamp(kd, 0.0, 1.0)); kd = kd - 1.0; }
    o.a = vec4(a, alpha_out(c.a));
    o.b = vec4(clamp(kd, 0.0, 1.0));
    return o;
}
//END_DUAL
