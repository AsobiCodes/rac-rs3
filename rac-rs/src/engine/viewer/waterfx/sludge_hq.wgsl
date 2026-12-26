
// Shared B137 sludge from waterfx/liquid_hq.rs with palette retention.
const LQ_FADE_NEAR: f32 = 80.0;
const LQ_FADE_FAR: f32 = 170.0;

// High quality only. The older look stays at distance and on cheaper presets.
fn sludge_x(c: vec2<i32>, p: vec3<f32>, view: vec3<f32>, dist: f32, fp: f32, jit: f32, uv0: vec2<f32>, on: f32) -> vec3<f32> {
	if (on < 0.5 || dist >= LQ_FADE_FAR) { return sludge(c, p, view, dist, fp, jit, uv0); }
	let col = lq_sludge(c, p, view, dist, fp, jit, uv0);
	if (dist <= LQ_FADE_NEAR) { return col; }
	return mix(col, sludge(c, p, view, dist, fp, jit, uv0), smoothstep(LQ_FADE_NEAR, LQ_FADE_FAR, dist));
}

// Two-phase flow: `p` carried along `dir` (units a second) in two phases of `per` seconds (a divisor of the 21600 s clock), half a
// period apart; a phase restarts only while its weight is 0, so the drift never stretches the pattern. a, b = the two points,
// wa = a's weight (b's = 1 - wa).
struct LqFlow { a: vec2<f32>, b: vec2<f32>, wa: f32 };
fn lq_flow(p: vec2<f32>, dir: vec2<f32>, t: f32, per: f32) -> LqFlow {
	let f0 = fract(t / per);
	let f1 = fract(t / per + 0.5);
	var o: LqFlow;
	o.a = p - dir * f0 * per;
	o.b = p - dir * f1 * per + vec2<f32>(31.7, 17.3);
	o.wa = 1.0 - abs(2.0 * f0 - 1.0);
	return o;
}

// Value-noise sum of `n` octaves (each twice finer, half as strong), each faded to its mean before it gets finer than a few
// pixels (`fpq` = a pixel in q units): (value about 0..1, slope in q units).
fn lq_fbm(q: vec2<f32>, fpq: f32, n: i32) -> vec3<f32> {
	var v = 0.0;
	var g = vec2<f32>(0.0);
	var f = 1.0;
	var a = 0.5;
	var tot = 0.0;
	for (var k = 0; k < n; k++) {
		let d = lnoise_d(q * f + vec2<f32>(f32(k) * 7.31, f32(k) * 3.17));
		let fade = 1.0 - smoothstep(0.18, 0.45, fpq * f);
		v += a * mix(0.5, d.x, fade);
		g += a * f * d.yz * fade;
		tot += a;
		f *= 2.03;
		a *= 0.5;
	}
	return vec3<f32>(v / tot, g / tot);
}

// A rising bubble in cells of `cell` units (`share` of the cells hold one, each on its own beat of `beat.x + beat.y * h` s):
// x, y = the dome's slope, z = the dome (0..1, its cap), w = the ring its pop leaves (0..1) + the pop's flash above 1.
fn lq_bubble(p: vec2<f32>, t: f32, cell: f32, rmax: f32, share: f32, beat: vec2<f32>, seed: vec2<i32>) -> vec4<f32> {
	let q = p / cell;
	let fl = floor(q);
	let i = vec2<i32>(fl);
	let h = lhash2(i + seed);
	if (h.x > share) { return vec4<f32>(0.0); }
	let ph = fract(t / (beat.x + beat.y * h.x / share) + h.y);
	let o = (q - fl - (0.3 + 0.4 * lhash2(i + seed + vec2<i32>(29, 613)))) * cell;
	let d = length(o);
	if (ph < 0.8) {
		let r = rmax * smoothstep(0.0, 0.8, ph);
		if (d >= r) { return vec4<f32>(0.0); }
		let cap = sqrt(max(r * r - d * d, 0.0));
		let s = o / max(cap, r * 0.25) * smoothstep(0.0, 0.1, ph) * 0.6;
		return vec4<f32>(s, cap / max(r, 1e-3), 0.0);
	}
	let k = (ph - 0.8) / 0.2;
	let ring = (1.0 - smoothstep(0.0, 0.05 + 0.1 * k, abs(d - rmax - 1.4 * rmax * k))) * (1.0 - k);
	let flash = (1.0 - smoothstep(0.0, rmax * 1.5, d)) * (1.0 - smoothstep(0.0, 0.15, k));
	return vec4<f32>(0.0, 0.0, 0.0, ring + flash * 2.0);
}

// The key light, else light from high up behind the view.
fn lq_light_dir(view: vec3<f32>) -> vec3<f32> {
	let hd = normalize(vec2<f32>(view.x, view.y) + vec2<f32>(1e-4, 0.0));
	return select(normalize(vec3<f32>(hd * 0.5, 0.86)), w.sun.xyz, w.sun.w > 0.0);
}

// The reflection of what stands round the point (screen space, softened by `soft`), else the air.
fn lq_reflect(p: vec3<f32>, n: vec3<f32>, view: vec3<f32>, dist: f32, jit: f32, air: vec3<f32>, soft: f32) -> vec3<f32> {
	var r = reflect(-view, n);
	r = normalize(vec3<f32>(r.xy, max(r.z, 0.04)));
	let hit = reflect_ray(p + vec3<f32>(0.0, 0.0, 0.02), r, jit);
	var refl = env(r, air);
	if (hit.w > 0.0) {
		refl = mix(refl, soft_scene(hit.xy, (soft + 0.014 * hit.z / (hit.z + dist)) * (1.0 + FAR_BLUR * smoothstep(FAR_FROM, FAR_TO, dist)), jit), hit.w);
	}
	return refl;
}

// How deep the liquid stands over the bed (the level drawn without it, mirror.rs `draw_bed`) at the pixel: 0..`deep` units,
// read bilinearly from the four bed depth texels round it; `deep` where the bed is out of reach.
fn lq_depth(p: vec3<f32>, uv0: vec2<f32>, deep: f32) -> f32 {
	let zw = project(p).z;
	let bd = vec2<i32>(textureDimensions(bed_depth));
	let bf = uv0 * vec2<f32>(bd) - 0.5;
	let b0 = vec2<i32>(floor(bf));
	let bw = bf - floor(bf);
	var dep = 0.0;
	for (var k = 0; k < 4; k++) {
		let o = vec2<i32>(k & 1, k >> 1);
		let zb = linear_depth(textureLoad(bed_depth, clamp(b0 + o, vec2<i32>(0), bd - vec2<i32>(1)), 0));
		let dk = select(deep, clamp(p.z - (w.eye.z + (p.z - w.eye.z) * zb / zw), 0.0, deep), zb > zw && zb < w.proj.w * 0.98);
		dep += dk * select(1.0 - bw.x, bw.x, o.x == 1) * select(1.0 - bw.y, bw.y, o.y == 1);
	}
	return dep;
}

// The retail picture's brightness round the point: five taps on a world disc of `rad` units (only taps on the liquid), so its
// own texture pattern is gone and only the level's light (night, shade, fog) stays.
fn lq_ambient(p: vec3<f32>, uv0: vec2<f32>, rad: f32) -> vec3<f32> {
	var acc = to_linear(textureSampleLevel(scene, lsamp, uv0, 0.0).rgb);
	var n = 1.0;
	for (var k = 0; k < 4; k++) {
		let a = f32(k) * 1.5708 + 0.4;
		let s = project(p + vec3<f32>(cos(a) * rad, sin(a) * rad, 0.0));
		if (on_screen(s) && pic_ok(s.xy)) {
			acc += to_linear(textureSampleLevel(scene, lsamp, s.xy, 0.0).rgb);
			n += 1.0;
		}
	}
	return acc / n;
}

// ---- Toxic sludge ----
// [b137 L2] Built ON retail's own sludge texture (its rings and blobs, read from the retail picture under the surface with a slow
// swirling churn, embossed into the normal), gradient-mapped from deep olive through lime to a hot yellow-green, over broad dark
// depths and bright patches (about 30 m), a marble carried by a two-phase flow (about 6 m), a curling glowing vein network on two
// scales, drifting crusted scum islands, domes of two sizes that swell, pop and leave a ripple, a glossy viscous skin. Every
// translation uses one constant flow (a flow that changes over the pool shears the pattern into long straight streaks over the
// clock: round 1's streak).
// [b137 L3] Near: every pattern is GRADIENT noise (`lq_gnoise_d`, octaves turned against each other): value noise's slope is 0 along
// every lattice line, and the swell's lit / mirrored normal drew those lines as long straight bright streaks
// Soft
// gradients: retail's texture through a soft knee (no clamp edge), a ramp of overlapping wide steps and a wide glow blend (L2's
// narrow ones posterized the HD pack's blobs into hard lime / olive patches); retail's own picture blended back near (its rings);
// domes shaded as domes (lit by their slope, a dark foot, a wet highlight); readable scum crust. The fumes are lavafx's toxic air
// (lavafx/fumes.rs), no longer wisps in this shader.
const SL_FLOW: vec2<f32> = vec2<f32>(0.05, -0.03);
const SL_ABYSS: vec3<f32> = vec3<f32>(0.006, 0.016, 0.002);
const SL_OLIVE: vec3<f32> = vec3<f32>(0.03, 0.065, 0.006);
const SL_BODY: vec3<f32> = vec3<f32>(0.08, 0.2, 0.012);
const SL_LIME: vec3<f32> = vec3<f32>(0.3, 0.68, 0.025);
const SL_GLOW: vec3<f32> = vec3<f32>(0.5, 1.0, 0.06);
const SL_HOT: vec3<f32> = vec3<f32>(0.9, 1.0, 0.38);
const SL_CRUST: vec3<f32> = vec3<f32>(0.07, 0.1, 0.02);
const SL_SCUM_AT: f32 = 0.67;
const SL_TINT: vec3<f32> = vec3<f32>(0.6, 0.9, 0.45);
// How strongly retail's own texture shapes the goo (its brightness against the local mean, through a soft knee), its emboss, and
// how much of retail's own picture comes back near (within `SL_RAW_NEAR` m, gone at `SL_RAW_FAR`).
const SL_PIC: f32 = 0.9;
const SL_EMBOSS: f32 = 0.45;
const SL_RAW: f32 = 0.45;
const SL_RAW_NEAR: f32 = 5.0;
const SL_RAW_FAR: f32 = 22.0;
// Each octave of `lq_gfbm` turned by this (about 37 degrees) against the one before.
const LQ_ROT: mat2x2<f32> = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);

// A unit gradient per lattice point.
fn lq_grad(i: vec2<i32>) -> vec2<f32> {
	let a = lhash(i) * 6.2831853;
	return vec2<f32>(cos(a), sin(a));
}

// Gradient noise at p: (value about 0..1, its slope). Unlike value noise (`lnoise_d`) its slope is not 0 along the lattice lines,
// so no straight line shows in a light or mirror that reads it.
fn lq_gnoise_d(p: vec2<f32>) -> vec3<f32> {
	let fl = floor(p);
	let i = vec2<i32>(fl);
	let f = p - fl;
	let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
	let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
	let ga = lq_grad(i);
	let gb = lq_grad(i + vec2<i32>(1, 0));
	let gc = lq_grad(i + vec2<i32>(0, 1));
	let gd = lq_grad(i + vec2<i32>(1, 1));
	let va = dot(ga, f);
	let vb = dot(gb, f - vec2<f32>(1.0, 0.0));
	let vc = dot(gc, f - vec2<f32>(0.0, 1.0));
	let vd = dot(gd, f - vec2<f32>(1.0, 1.0));
	let k = va - vb - vc + vd;
	let v = va + u.x * (vb - va) + u.y * (vc - va) + u.x * u.y * k;
	let g = ga + u.x * (gb - ga) + u.y * (gc - ga) + u.x * u.y * (ga - gb - gc + gd) + du * (vec2<f32>(vb - va, vc - va) + u.yx * k);
	return vec3<f32>(0.5 + 0.8 * v, 0.8 * g);
}
fn lq_gnoise(p: vec2<f32>) -> f32 {
	return lq_gnoise_d(p).x;
}

// `lq_fbm` of gradient noise, each octave turned (`LQ_ROT`): (value about 0..1, slope in q units).
fn lq_gfbm(q: vec2<f32>, fpq: f32, n: i32) -> vec3<f32> {
	var v = 0.0;
	var g = vec2<f32>(0.0);
	var f = 1.0;
	var a = 0.5;
	var tot = 0.0;
	var r = mat2x2<f32>(1.0, 0.0, 0.0, 1.0);
	for (var k = 0; k < n; k++) {
		let d = lq_gnoise_d(r * (q * f) + vec2<f32>(f32(k) * 7.31, f32(k) * 3.17));
		let fade = 1.0 - smoothstep(0.18, 0.45, fpq * f);
		v += a * mix(0.5, d.x, fade);
		g += a * f * (transpose(r) * d.yz) * fade;
		tot += a;
		f *= 2.03;
		a *= 0.5;
		r = LQ_ROT * r;
	}
	return vec3<f32>(v / tot, g / tot);
}

// The colour ramp of the goo's "heat" h (0 = the dark depth, 1 = the hottest glow): wide overlapping steps (no hard band).
fn sl_ramp(h: f32) -> vec3<f32> {
	var c = mix(SL_ABYSS, SL_OLIVE, smoothstep(0.0, 0.3, h));
	c = mix(c, SL_BODY, smoothstep(0.15, 0.6, h));
	c = mix(c, SL_LIME, smoothstep(0.42, 0.88, h));
	c = mix(c, SL_GLOW, smoothstep(0.7, 1.0, h));
	return mix(c, SL_HOT, smoothstep(0.9, 1.12, h));
}

// Retail's sludge picture at world xy p + o on the surface plane (linear rgb; the pixel's own picture off the liquid).
fn sl_pic(p: vec3<f32>, o: vec2<f32>, uv0: vec2<f32>) -> vec3<f32> {
	var uv = project(p + vec3<f32>(o, 0.0)).xy;
	if (!wet(uv, false)) { uv = uv0; }
	return to_linear(textureSampleLevel(scene, lsamp, uv, 0.0).rgb);
}

// Curling veins at q (vein units): the ridge lines of a twice domain-warped gradient noise (marble veins: they curl and branch,
// never a cell net), broken into runs by a second noise. x = the line (0..1), y = its soft glow round it, z = a value along it (for
// the pulse's phase). `aa` = a pixel in q units.
fn sl_veins(q: vec2<f32>, t: f32, aa: f32, wid: f32) -> vec3<f32> {
	let w1 = vec2<f32>(lq_gnoise(q * 0.5 + vec2<f32>(3.1, 1.7 + t * 0.02)), lq_gnoise(q * 0.5 + vec2<f32>(8.3 - t * 0.017, 5.2))) - 0.5;
	let q1 = q + w1 * 2.4;
	let w2 = vec2<f32>(lq_gnoise(q1 * 1.3 + vec2<f32>(1.3, 9.9)), lq_gnoise(q1 * 1.3 + vec2<f32>(6.6, 2.4))) - 0.5;
	let q2 = q1 + w2 * 0.8;
	let n1 = lq_gnoise_d(q2);
	let n2 = lq_gnoise_d(LQ_ROT * q2 * 2.1 + vec2<f32>(4.0, 7.0));
	let nd = vec3<f32>(n1.x * 0.65 + n2.x * 0.35, n1.yz * 0.65 + transpose(LQ_ROT) * n2.yz * 0.735);
	// The ridge: distance (in q units) to the noise's mid value, from its slope.
	let d = abs(nd.x - 0.5) / max(length(nd.yz), 0.2);
	let run = smoothstep(0.3, 0.55, lq_gnoise(q * 0.35 + vec2<f32>(9.3, 1.1)));
	// A line narrower than its antialiasing keeps its energy (dimmer, not a broad band far away).
	let keep = (wid + 0.02) / (wid + 0.02 + aa * 1.5);
	return vec3<f32>((1.0 - smoothstep(wid, wid + 0.03 + aa * 1.5, d)) * keep, exp(-d / (0.14 + aa)) * keep, lq_gnoise(q2 * 0.3)) * run;
}

// The marbled goo at q (marble units): a domain-warped gradient noise. (marble 0..1, its slope).
fn sl_goo(q: vec2<f32>, fpq: f32) -> vec3<f32> {
	let wq = lq_gfbm(q * 0.45 + vec2<f32>(5.2, 1.3), fpq * 0.45, 2);
	let wq2 = lq_gfbm(q * 0.45 + vec2<f32>(1.9, 8.6), fpq * 0.45, 2);
	return lq_gfbm(q + (vec2<f32>(wq.x, wq2.x) - 0.5) * 3.2, fpq, 4);
}

fn lq_sludge(c: vec2<i32>, p: vec3<f32>, view: vec3<f32>, dist: f32, fp: f32, jit: f32, uv0: vec2<f32>) -> vec3<f32> {
	let t = w.eye.w;
	let sun_on = clamp(w.sun.w / 2.2, 0.0, 1.0);
	let l = lq_light_dir(view);
	let drift = p.xy - SL_FLOW * t;
	// Heavy swells (about 7 and 3 units, drifting), their height for the glow in the hollows.
	let swn = lq_gfbm(drift * 0.14 + vec2<f32>(9.7, t * 0.015), fp * 0.14 * 1.6, 2);
	let hs = swn.x;
	let swg = swn.yz * 0.14;
	// Retail's own texture under a slow swirling churn (about 6 and 2 units, up to half a unit), against its local mean (so the
	// level's light stays out of it), through a soft knee; its slope embossed (low-passed over five taps a third of a unit apart:
	// the texture pack's grain stays out; faded when finer than a pixel).
	let o1 = vec2<f32>(lq_gnoise(p.xy * 0.16 + vec2<f32>(t * 0.05, 1.7)), lq_gnoise(p.xy * 0.16 + vec2<f32>(4.2, -t * 0.045))) - 0.5;
	let o2 = vec2<f32>(lq_gnoise(p.xy * 0.5 + vec2<f32>(-t * 0.09, 7.1)), lq_gnoise(p.xy * 0.5 + vec2<f32>(2.9, t * 0.08))) - 0.5;
	let off = o1 * 0.9 + o2 * 0.3 + swg * 0.2;
	let et = 0.35;
	let c0 = sl_pic(p, off, uv0);
	let px = luma(sl_pic(p, off + vec2<f32>(et, 0.0), uv0));
	let mx = luma(sl_pic(p, off - vec2<f32>(et, 0.0), uv0));
	let py = luma(sl_pic(p, off + vec2<f32>(0.0, et), uv0));
	let my = luma(sl_pic(p, off - vec2<f32>(0.0, et), uv0));
	let pic = (luma(c0) * 2.0 + px + mx + py + my) / 6.0;
	let amb = lq_ambient(p, uv0, max(3.0, fp * 6.0));
	let lam = max(luma(amb), 1e-4);
	let r0 = (pic / lam - 1.0) * SL_PIC;
	let rel = r0 / (1.0 + abs(r0) * 1.6);
	let ef = (1.0 - smoothstep(0.08, 0.3, fp)) * SL_EMBOSS / lam;
	let pg0 = vec2<f32>(px - mx, py - my) / (2.0 * et) * ef;
	let pg = pg0 / (1.0 + length(pg0) * 1.5);
	// Broad depths and bright patches (about 30 units), the marble (two-phase flow, about 6 units).
	let zone = lq_gfbm(drift * 0.035 + vec2<f32>(4.4, 2.2), fp * 0.035, 3).x;
	let fl = lq_flow(p.xy, SL_FLOW, t, 12.0);
	let ga = sl_goo(fl.a * 0.16, fp * 0.16);
	let gb = sl_goo(fl.b * 0.16, fp * 0.16);
	let mm = clamp((mix(gb.x, ga.x, fl.wa) - 0.5) * 2.0 + 0.5, 0.0, 1.0);
	let gs = mix(gb.yz, ga.yz, fl.wa) * 0.16;
	// Veins: big ones (about 9 units) and fine ones near (about 2.5 units), lit by pulses running along them.
	let vq1 = (p.xy - SL_FLOW * t * 0.8) * 0.11;
	let v1 = sl_veins(vq1, t, fp * 0.11, 0.016);
	// (the big veins fade under the eye: a grazing look drew them as long straight bands)
	let nv = 0.12 + 0.88 * smoothstep(3.0, 14.0, dist);
	let vf = 1.0 - smoothstep(0.05, 0.12, fp * 0.4);
	// (The near-only parts are skipped where they would be faded out: cost.)
	var v2 = vec3<f32>(0.0);
	if (vf > 0.0) { v2 = sl_veins(LQ_ROT * (p.xy - SL_FLOW * t * 1.1) * 0.4 + vec2<f32>(17.0, 3.0), t * 1.3, fp * 0.4, 0.012) * vf; }
	let run1 = 0.55 + 0.45 * sin(t * 1.3 - dot(p.xy, vec2<f32>(0.21, 0.13)) + v1.z * 6.2832);
	let run2 = 0.5 + 0.5 * sin(t * 2.1 - dot(p.xy, vec2<f32>(-0.4, 0.55)) + v2.z * 6.2832);
	// Scum islands: crusted blobs drifting slowly (a warped gradient noise above `SL_SCUM_AT`), wrinkled, with a soft lime rim.
	let zq = (p.xy - SL_FLOW * t * 0.7) * 0.16;
	let zw = vec2<f32>(lq_gnoise(zq * 0.7 + vec2<f32>(2.0, 9.0)), lq_gnoise(zq * 0.7 + vec2<f32>(7.0, 1.0))) - 0.5;
	let sc = lq_gfbm(zq + zw * 1.6, fp * 0.16, 3);
	let aa = fp * 0.16 * 3.0;
	let scx = (sc.x - 0.5) * 1.8 + 0.5;
	let scum = smoothstep(SL_SCUM_AT, SL_SCUM_AT + 0.07 + aa * 1.8, scx);
	let srim = exp(-abs(scx - SL_SCUM_AT + 0.02) / (0.035 + aa)) * (1.0 - scum);
	var wrk = vec3<f32>(0.5, 0.0, 0.0);
	if (scum > 0.0) { wrk = lq_gfbm(p.xy * 1.4 + vec2<f32>(3.0, 8.0), fp * 1.4, 3); }
	// Bubbles: big domes (cells 2.6 units), small ones (cells 1.1), froth along the fine veins (cells 0.45, near).
	let bf = 1.0 - smoothstep(0.08, 0.25, fp);
	let bub = lq_bubble(p.xy, t, 2.6, 0.45, 0.6, vec2<f32>(4.0, 8.0), vec2<i32>(733, 151)) * bf * (1.0 - scum);
	var bub2 = vec4<f32>(0.0);
	if (fp < 0.12) { bub2 = lq_bubble(p.xy + vec2<f32>(0.7, 0.4), t, 1.1, 0.17, 0.5, vec2<f32>(2.5, 4.0), vec2<i32>(211, 907)) * (1.0 - smoothstep(0.04, 0.12, fp)) * (1.0 - scum); }
	let ff = 1.0 - smoothstep(0.02, 0.06, fp);
	var froth = vec4<f32>(0.0);
	if (ff > 0.0) { froth = lq_bubble(p.xy + vec2<f32>(11.0, 5.0), t, 0.45, 0.08, 0.5, vec2<f32>(1.2, 2.5), vec2<i32>(97, 401)) * ff * max(v2.x, v1.x) * (1.0 - scum); }
	// The heat: retail's texture, the marble, the zones, the veins' halo; the hollows of the swell glow; a dome's skin glows a
	// little through, a pop flashes, its ripple a faint ring.
	var h = 0.42 + rel * (0.32 + 0.14 * (1.0 - smoothstep(3.0, 15.0, dist))) + (mm - 0.5) * 0.26 + (zone - 0.5) * 0.55 + (0.5 - hs) * 0.4;
	let vein = max(v1.x * nv * (0.55 + 0.45 * run1), v2.x * 0.5 * (0.5 + 0.5 * run2)) * (0.45 + 0.55 * smoothstep(0.3, 0.6, zone));
	let halo = max(v1.y * nv * (0.55 + 0.45 * run1), v2.y * 0.4 * (0.5 + 0.5 * run2)) * (0.45 + 0.55 * smoothstep(0.3, 0.6, zone));
	h += halo * 0.2;
	h += bub.z * 0.12 + bub2.z * 0.1;
	h = mix(h, 0.97, clamp(max(bub.w - 1.0, 0.0) * 0.8 + min(bub.w, 1.0) * 0.25 + min(bub2.w, 1.0) * 0.2, 0.0, 1.0));
	h = clamp(h, 0.0, 1.05);
	// The normal: the swell, the marble, retail's texture embossed, the domes, wrinkles on the scum.
	let s = swg * 1.4 + gs * 0.6 + pg * (1.0 - scum) + bub.xy * 1.5 + bub2.xy * 1.5 + froth.xy * 0.6 + wrk.yz * 1.4 * 0.35 * scum;
	let n = normalize(vec3<f32>(-s, 1.0));
	let nl = max(dot(n, l), 0.0);
	// Colour: the ramp; its dark part lit, its glowing part its own light (a wide blend: no band); the scum crust on top.
	let em = smoothstep(0.4, 0.98, h);
	var col = sl_ramp(h) * mix((0.34 + 0.08 * smoothstep(3.0, 15.0, dist)) + 0.9 * nl * (0.4 + 0.6 * sun_on), 1.0, em);
	// Retail's own picture near (its rings and blobs, as retail lights them), under the new layers.
	let rw = SL_RAW * (1.0 - smoothstep(SL_RAW_NEAR, SL_RAW_FAR, dist)) * (1.0 - scum);
	col = mix(col, c0 * vec3<f32>(0.85, 1.0, 0.7), rw);
	// Domes: lit by their own slope (the light side bright, the far side and the foot dark), whatever their glow.
	let dome = smoothstep(0.0, 0.2, max(bub.z, bub2.z));
	let dl = dot(normalize(vec3<f32>(-(bub.xy + bub2.xy) * 1.5, 1.0)), l);
	col *= mix(1.0, (0.55 + 0.75 * max(dl, 0.0)) * (0.7 + 0.3 * smoothstep(0.0, 0.35, max(bub.z, bub2.z))), dome);
	let crust = mix(SL_CRUST * (0.6 + 0.9 * wrk.x), SL_BODY * 0.7, smoothstep(0.55, 0.8, wrk.x) * 0.5) * (0.6 + 0.8 * nl);
	col = mix(col, crust, scum);
	col += SL_LIME * srim * (0.24 + 0.12 * run1);
	// Gloss: reflection (Fresnel, tinted by the goo, added), the sharp highlight of a viscous skin, an oily sheen in slicks.
	let ndv = clamp(dot(n, view), 0.0, 1.0);
	let fres = 0.04 + 0.96 * pow(1.0 - ndv, 5.0);
	let refl = lq_reflect(p, n, view, dist, jit, SL_OLIVE, 0.004);
	col = mix(col, col * 0.6 + refl * SL_TINT, clamp(fres * 0.7 * (1.0 - 0.7 * scum), 0.0, 0.5) * (1.0 - 0.6 * em));
	let hv = normalize(l + view);
	let e = 60.0 / (1.0 + fp * 30.0);
	col += vec3<f32>(0.9, 1.0, 0.75) * pow(max(dot(n, hv), 0.0), e) * (e + 8.0) * 0.005 * (0.4 + 0.6 * sun_on) * (1.0 - 0.8 * scum) * (1.0 + 1.5 * dome);
	let slick = smoothstep(0.5, 0.7, lq_gnoise((p.xy - SL_FLOW * t * 0.9) * 0.08 + vec2<f32>(6.1, 2.8))) * (1.0 - scum) * (1.0 - em) * (1.0 - smoothstep(0.02, 0.06, fp)) * (1.0 - smoothstep(4.0, 12.0, dist));
	if (slick > 0.0) {
		let thick = lq_gfbm((p.xy - SL_FLOW * t * 0.9) * 0.6, fp * 0.6, 2).x;
		let film = 0.5 + 0.5 * cos(6.2832 * (thick * 2.2 + ndv * 1.3 + vec3<f32>(0.0, 0.33, 0.67)));
		// (faded at grazing angles: low over the pool the film turned into big red / blue patches)
		col += (film * film - 0.3) * (0.012 + fres * 0.02) * slick * smoothstep(0.1, 0.35, ndv);
	}
	// The veins glow (their own light, over everything but the scum).
	col += (SL_GLOW * 0.6 * vein + SL_HOT * 0.4 * vein * vein + SL_GLOW * 0.08 * halo) * (1.0 - scum);
	// Pops flash white-hot; froth sparkles.
	col += SL_HOT * max(bub.w - 1.0, 0.0) * 0.5 + SL_HOT * max(bub2.w - 1.0, 0.0) * 0.3 + SL_GLOW * min(froth.w, 1.0) * 0.25;
	// Keep the level's hue, including the purple sea and teal model surfaces.
	// Use the ramp for detail contrast, limiting both lifted blacks and bloom.
	if (keep_colour()) {
		let body = mix(c0, amb, 0.18);
		let shape = clamp(0.65 + 1.65 * luma(col), 0.65, 1.85);
		return body * shape;
	}
	return col;
}
