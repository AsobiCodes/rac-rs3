// [PC] Energy barriers (energyfield.rs): a flat sheet of energy (round or square outline) or a dome, one instance each. It is drawn first in
// the particle pass, over a copy of the solid scene: that picture is bent a little, tinted, and the field's own light is laid on it.
// Group 0 the level shader's block (view_proj), 1 this pass, 2 the soft-particle block of partfx.rs (scene depth).
struct U { view_proj: mat4x4<f32> };
@group(0) @binding(0) var<uniform> u: U;

// c: middle, kind (0 square sheet, 1 round sheet, 2 dome, 3 horn: rings that leave c along a and grow, 4 shell: rings that
// run over a ball from pole to pole along a, 5 blade: a flat spinning disc in the plane x, y); a: thin half axis, strength 0..1; x, y: the other half axes, w = length (m);
// tint: colour, cell size (m); hit: place on the sheet (m along x, y; dome: unit direction), age s (< 0 none).
struct Field { c: vec4<f32>, a: vec4<f32>, x: vec4<f32>, y: vec4<f32>, tint: vec4<f32>, hit: array<vec4<f32>, 4> };
struct FU { eye: vec4<f32>, t: vec4<f32>, k: vec4<f32>, f: array<Field, 16> };
@group(1) @binding(0) var<uniform> fu: FU;
@group(1) @binding(1) var art: texture_2d_array<f32>;
@group(1) @binding(2) var rep: sampler;
@group(1) @binding(3) var back: texture_2d<f32>;
@group(1) @binding(4) var edge: sampler;

struct SoftU { p: vec4<f32>, n: vec4<f32>, l: array<vec4<f32>, 16> };
@group(2) @binding(0) var<uniform> soft: SoftU;
@group(2) @binding(1) var soft_depth: texture_depth_multisampled_2d;

const SEG_U: u32 = 40u;
const SEG_V: u32 = 24u;
const PI: f32 = 3.14159265;
const HIT_S: f32 = 1.1;
// Cells across one repeat of the pattern picture.
const CELLS: f32 = 14.0;

// The depth rebuilt from w (viewer.rs world_clip, as shieldfx.wgsl).
fn world_clip(m: mat4x4<f32>, p: vec3<f32>) -> vec4<f32> {
	var c = m * vec4<f32>(p, 1.0);
	let wr = vec4<f32>(m[0][3], m[1][3], m[2][3], m[3][3]);
	let zr = vec4<f32>(m[0][2], m[1][2], m[2][2], m[3][2]);
	let ww = dot(wr.xyz, wr.xyz);
	if (ww > 1.0e-6) {
		let a = dot(zr.xyz, wr.xyz) / ww;
		let d = zr.xyz - a * wr.xyz;
		if (dot(d, d) <= 1.0e-10 * ww) {
			c.z = a * c.w + (zr.w - a * wr.w);
		}
	}
	return c;
}

struct VOut {
	@builtin(position) pos: vec4<f32>,
	@location(0) q: vec3<f32>,
	@location(1) wp: vec3<f32>,
	@location(2) @interpolate(flat) id: u32,
};

@vertex
fn vs_field(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
	var o: VOut;
	let f = fu.f[ii];
	var du = array<u32, 6>(0u, 1u, 1u, 0u, 1u, 0u);
	var dv = array<u32, 6>(0u, 0u, 1u, 0u, 1u, 1u);
	let k = vi % 6u;
	let q = vi / 6u;
	o.id = ii;
	let sheet = f.c.w < 1.5 || f.c.w > 4.5;
	if (sheet) {
		o.q = vec3<f32>(f32(du[k]) * 2.0 - 1.0, f32(dv[k]) * 2.0 - 1.0, 0.0);
		o.wp = f.c.xyz + f.x.xyz * o.q.x + f.y.xyz * o.q.y;
	} else {
		let ph = f32(q % SEG_U + du[k]) / f32(SEG_U) * 2.0 * PI;
		let up = f32(q / SEG_U + dv[k]) / f32(SEG_V);
		let th = up * PI * select(1.0, 0.5, f.c.w > 2.5 && f.c.w < 3.5);
		if (f.c.w > 2.5) {
			o.q = vec3<f32>(cos(ph) * sin(th), sin(ph) * sin(th), up);
			o.wp = f.c.xyz + f.a.xyz * (select(0.0, 1.0, f.c.w < 3.5) - cos(th)) + f.x.xyz * o.q.x + f.y.xyz * o.q.y;
			o.pos = world_clip(u.view_proj, o.wp);
			if (f.a.w <= 0.0) {
				o.pos = vec4<f32>(0.0, 0.0, -1.0, 1.0);
			}
			return o;
		}
		o.q = vec3<f32>(cos(ph) * sin(th), sin(ph) * sin(th), cos(th));
		o.wp = f.c.xyz + f.a.xyz * o.q.x + f.x.xyz * o.q.y + f.y.xyz * o.q.z;
	}
	o.pos = world_clip(u.view_proj, o.wp);
	if (f.a.w <= 0.0 || (sheet && q > 0u)) {
		o.pos = vec4<f32>(0.0, 0.0, -1.0, 1.0);
	}
	return o;
}

fn view_depth(z: f32) -> f32 {
	return soft.p.x * soft.p.y / (soft.p.y - z * (soft.p.y - soft.p.x));
}

fn scene_depth(p: vec2<f32>) -> f32 {
	let last = vec2<i32>(textureDimensions(soft_depth)) - vec2<i32>(1);
	return view_depth(textureLoad(soft_depth, clamp(vec2<i32>(p), vec2<i32>(0), last), 0));
}

// What the field shows at the place m (m on the sheet). gx, gy: the change of m from pixel to pixel.
struct Skin { line: f32, cell: f32, cloud: f32, vein: f32, slope: vec2<f32> };

fn skin(m: vec2<f32>, gx: vec2<f32>, gy: vec2<f32>, cell: f32, seed: f32) -> Skin {
	var s: Skin;
	let t = fu.t.x;
	let k = 1.0 / (cell * CELLS);
	let h = textureSampleGrad(art, rep, m * k, 0, gx * k, gy * k);
	let px = max(length(gx), length(gy)) / cell; // one pixel in cells
	// R = twice the distance to the cell's edge: a line about 0.035 cells wide, never under a pixel; it fades where the cells get too small.
	let w = max(0.035, px * 0.75);
	s.line = (1.0 - smoothstep(w * 0.55, w * 1.45, h.r * 0.5)) * (1.0 - smoothstep(0.16, 0.42, px)) * min(1.0, 0.035 / w + 0.35);
	s.cell = h.g;
	let b = 0.42 * k;
	let o1 = vec2<f32>(0.11, -0.31) * t * 0.09 + seed;
	let o2 = vec2<f32>(-0.23, -0.12) * t * 0.09 + seed * 1.7;
	let c1 = textureSampleGrad(art, rep, m * b + o1, 1, gx * b, gy * b);
	let e = b * 1.93;
	let c2 = textureSampleGrad(art, rep, m.yx * e + o2 + (c1.ba - 0.5) * 0.12, 1, gx.yx * e, gy.yx * e);
	s.cloud = clamp((c1.r * 0.6 + c2.r * 0.6) - 0.1, 0.0, 1.0);
	s.vein = clamp(c1.g * c2.r * 1.5 + c2.g * c1.r * 0.8, 0.0, 1.0);
	s.slope = (c1.ba - 0.5) * 1.3 + (c2.ab - 0.5) * 0.7;
	return s;
}

// The skin of a dome: three flat ones by the direction.
fn skin_dome(q: vec3<f32>, r: f32, gx: vec3<f32>, gy: vec3<f32>, cell: f32) -> Skin {
	var w = pow(abs(q), vec3<f32>(8.0));
	w = w / (w.x + w.y + w.z);
	let a = skin(q.yz * r, gx.yz * r, gy.yz * r, cell, 0.13);
	let b = skin(q.xz * r, gx.xz * r, gy.xz * r, cell, 0.57);
	let c = skin(q.xy * r, gx.xy * r, gy.xy * r, cell, 0.81);
	return Skin(a.line * w.x + b.line * w.y + c.line * w.z, a.cell * w.x + b.cell * w.y + c.cell * w.z, a.cloud * w.x + b.cloud * w.y + c.cloud * w.z,
		a.vein * w.x + b.vein * w.y + c.vein * w.z, a.slope * w.x + b.slope * w.y + c.slope * w.z);
}

struct FxOut { @location(0) c: vec4<f32>, @location(1) glow: vec4<f32> };

// Rings of energy that run over a horn or a shell: a fine hot line, a soft skirt behind it, torn a little by the flow picture; they grow out
// of the body, fade on their way and bend the scene behind them.
fn rings(i: VOut) -> FxOut {
	let f = fu.f[i.id];
	let t = fu.t.x;
	let up = i.q.z;
	let gu = dpdx(i.q);
	let gv = dpdy(i.q);
	// A horn carries five rings; they keep their way per second whatever their number.
	let horn = f.c.w < 3.5;
	let n = 5.0;
	let b = 0.21;
	let o1 = vec2<f32>(0.031, -0.047) * t + f32(i.id) * 0.29;
	let c1 = textureSampleGrad(art, rep, i.q.xy * b + o1, 1, gu.xy * b, gv.xy * b);
	let c2 = textureSampleGrad(art, rep, i.q.yx * b * 2.3 - o1 * 1.7, 1, gu.yx * b * 2.3, gv.yx * b * 2.3);
	let v = up * n - t * fu.t.y * select(1.0, 1.67, horn) + (c1.r - 0.5) * 0.30 + (c2.r - 0.5) * 0.16;
	let x = fract(v) - 0.5; // 0 on the line, > 0 before it
	let px = max(abs(dpdx(up)), abs(dpdy(up))) * n;
	let w = max(0.030, px * 1.1);
	let line = exp(-x * x / (w * w)) * min(1.0, 0.030 / w + 0.45);
	let skirt = select(exp(-abs(x) * 7.0), exp(-abs(x) * 16.0), x > 0.0);
	let way = smoothstep(select(0.03, 0.01, horn), select(0.20, 0.09, horn), up) * pow(1.0 - up, 0.8) * select(1.0, 1.0 - 0.6 * up, f.c.w < 3.5);
	let own = view_depth(i.pos.z);
	let sd = scene_depth(i.pos.xy);
	let soft_ = smoothstep(0.0, 0.10, sd - own);
	let st = clamp(f.a.w, 0.0, 1.0) * way * soft_;
	let vein = clamp(c1.g * c2.r * 1.5 + c2.g * c1.r * 0.8, 0.0, 1.0);
	let light = (line * (1.5 + 1.2 * vein) + skirt * (0.16 + 0.55 * vein)) * st * fu.k.y;
	let col = f.tint.rgb;
	let hot = clamp(line * (0.42 + 0.4 * vein) * st, 0.0, 0.7);
	let own_light = mix(col, vec3<f32>(max(col.r, max(col.g, col.b))) * 0.92, hot * hot) * light / (1.0 + 0.30 * light);
	let size = vec2<f32>(textureDimensions(back));
	var at = i.pos.xy + ((c1.ba - 0.5) * 0.02 + vec2<f32>(x, -x) * 0.012) * skirt * fu.k.x * clamp(14.0 / max(own, 2.0), 0.25, 1.0) * size.y * st;
	if (scene_depth(at) < own * 0.995) {
		at = i.pos.xy;
	}
	let behind = max(textureSampleLevel(back, edge, at / size, 0.0).rgb, vec3<f32>(0.0));
	let a = clamp(skirt * st * 0.8, 0.0, 0.8);
	var o: FxOut;
	o.c = vec4<f32>(behind * a + own_light, a);
	o.glow = vec4<f32>(own_light * (0.05 + 0.12 * hot) * fu.k.w, 0.0);
	return o;
}

// A spinning blade: curved arms with a sharp front and a tail that dies away, a toothed cutting edge, a hot hub, light beyond the edge. The
// flow picture turns with it, so the energy in it moves; the scene behind is dragged round a little.
fn blade(i: VOut) -> FxOut {
	let f = fu.f[i.id];
	let q = i.q.xy;
	let r = length(q);
	let px = max(length(dpdx(q)), length(dpdy(q)));
	if (r >= 1.0) {
		discard;
	}
	let turn = fract(fu.t.x * 4.1 + f32(i.id) * 0.37) * 2.0 * PI;
	let cs = vec2<f32>(cos(turn), sin(turn));
	let p = vec2<f32>(q.x * cs.x - q.y * cs.y, q.x * cs.y + q.y * cs.x);
	let ang = atan2(p.y, p.x) / (2.0 * PI);
	let c1 = textureSampleGrad(art, rep, p * 0.34 + fu.t.x * 0.05, 1, dpdx(q) * 0.34, dpdy(q) * 0.34);
	let c2 = textureSampleGrad(art, rep, p.yx * 0.81 - fu.t.x * 0.08, 1, dpdx(q) * 0.81, dpdy(q) * 0.81);
	let vein = clamp(c1.g * c2.r * 1.5 + c2.g * c1.r * 0.8, 0.0, 1.0);
	// Arms: 0 at the sharp front, running to 1 behind it.
	let s = fract(ang * 4.0 + r * 0.62);
	let ends = clamp(px * 3.0 / max(r, 0.05), 0.02, 0.3);
	let arm = exp(-s * 3.4) * smoothstep(0.0, ends, s) + (1.0 - smoothstep(0.0, ends, 1.0 - s)) * 0.6;
	let inside = 1.0 - smoothstep(0.76, 0.83, r);
	let body = (0.10 + 0.90 * arm) * inside * smoothstep(0.10, 0.30, r);
	// The edge stands out where an arm ends.
	let e = 0.77 + 0.055 * exp(-s * 5.0);
	let w = max(0.016, px * 1.1);
	let cut = exp(-(r - e) * (r - e) / (w * w)) * min(1.0, 0.016 / w + 0.4) * (0.45 + 0.75 * arm);
	let inner = exp(-pow((r - 0.27) / max(0.022, px * 1.1), 2.0)) * 0.55;
	let hub = exp(-r * r * 60.0);
	let air = select(exp(-(e - r) * 9.0) * 0.35, exp(-(r - e) * 17.0) * 0.55, r > e) * (1.0 - smoothstep(0.86, 1.0, r));
	let own = view_depth(i.pos.z);
	let soft_ = smoothstep(0.0, 0.12, scene_depth(i.pos.xy) - own);
	let st = clamp(f.a.w, 0.0, 1.0) * soft_;
	let light = (body * (0.30 + 0.95 * vein) + cut * 1.7 + inner + hub * 1.4 + air) * st * fu.k.y;
	let col = f.tint.rgb;
	let hot = clamp(cut * 0.75 + hub * 0.8 + arm * inside * vein * 0.6, 0.0, 0.85);
	let own_light = mix(col, vec3<f32>(max(col.r, max(col.g, col.b))) * 0.95, hot * hot) * light / (1.0 + 0.30 * light);
	let size = vec2<f32>(textureDimensions(back));
	let drag = vec2<f32>(-q.y, q.x) * 0.010 + (c1.ba - 0.5) * 0.012;
	var at = i.pos.xy + drag * (body + air) * fu.k.x * clamp(14.0 / max(own, 2.0), 0.25, 1.0) * size.y * st;
	if (scene_depth(at) < own * 0.995) {
		at = i.pos.xy;
	}
	let behind = max(textureSampleLevel(back, edge, at / size, 0.0).rgb, vec3<f32>(0.0));
	let a = clamp((body * 0.75 + cut + air * 0.4) * st, 0.0, 0.9);
	var o: FxOut;
	o.c = vec4<f32>(behind * a * mix(1.0, 0.45, clamp(body + cut, 0.0, 1.0)) + own_light, a);
	o.glow = vec4<f32>(own_light * (0.06 + 0.16 * hot) * fu.k.w, 0.0);
	return o;
}

@fragment
fn fs_field(i: VOut) -> FxOut {
	let f = fu.f[i.id];
	if (f.c.w > 4.5) {
		return blade(i);
	}
	if (f.c.w > 2.5) {
		return rings(i);
	}
	let half = vec2<f32>(f.x.w, f.y.w);
	let flat_ = f.c.w < 1.5;
	let ray = i.wp - fu.eye.xyz;
	let far = length(ray);
	// The scene behind this pixel: its place, its surface (from the neighbours) and how far that surface is from this point of the field.
	let own = view_depth(i.pos.z);
	let sd = scene_depth(i.pos.xy);
	let hitp = fu.eye.xyz + ray * (sd / max(own, 1.0e-3));
	let nrm = cross(dpdx(hitp), dpdy(hitp));
	let gx = dpdx(i.q);
	let gy = dpdy(i.q);
	let wpx = max(length(dpdx(i.wp)), length(dpdy(i.wp)));

	// Distance to the outline (m, inside > 0).
	let m = i.q.xy * half;
	var d = 1.0e3;
	if (f.c.w < 0.5) {
		let e = half - abs(m);
		d = min(e.x, e.y);
	} else if (flat_) {
		let l = max(length(i.q.xy), 1.0e-4);
		d = (1.0 - l) * l / max(length(i.q.xy / half), 1.0e-5);
	}
	let cover = select(1.0, clamp(d / max(wpx, 1.0e-4), 0.0, 1.0), flat_);
	if (cover <= 0.0) {
		discard;
	}

	var s: Skin;
	if (flat_) {
		s = skin(m, gx.xy * half, gy.xy * half, f.tint.w, f32(i.id) * 0.29);
	} else {
		s = skin_dome(normalize(i.q), half.x, gx, gy, f.tint.w);
	}

	// Opening and closing: the field fills cell by cell, a bright line runs before it.
	let st = clamp(f.a.w, 0.0, 1.0);
	let order = s.cell * 0.55 + s.cloud * 0.45;
	let on = select(smoothstep(order - 0.12, order + 0.02, st * 1.14 - 0.02), 1.0, st >= 0.999);
	let front = select(exp(-abs(order - st * 1.1) * 16.0) * 0.8, 0.0, st >= 0.999 || st <= 0.0);

	// Where it meets floor, walls and pillars.
	let gap = i.wp - hitp;
	let nl = length(nrm);
	let near = 1.0 - smoothstep(0.9, 2.6, length(gap));
	let sep = select(length(gap), abs(dot(gap, nrm / max(nl, 1.0e-12))), nl > 1.0e-9);
	let rimw = max(0.09, wpx * 2.0);
	let rim = (exp(-sep / rimw) + 0.32 * exp(-sep / (rimw * 5.0))) * near;
	// Its free outline.
	let ow = max(0.10, wpx * 1.8);
	let line = (exp(-d / ow) + 0.34 * exp(-d / 0.75)) * (0.75 + 0.5 * s.cloud);
	// A dome shines at its side.
	let fres = select(pow(1.0 - abs(dot(normalize(ray), normalize(cross(dpdx(i.wp), dpdy(i.wp))))), 3.0), 0.0, flat_);

	// Ripples where something went through or struck it.
	var wave = 0.0;
	var push = vec2<f32>(0.0);
	for (var k = 0; k < 4; k = k + 1) {
		let h = f.hit[k];
		if (h.w < 0.0 || h.w > HIT_S) {
			continue;
		}
		let a = h.w / HIT_S;
		let to = select(vec2<f32>(acos(clamp(dot(normalize(i.q), h.xyz), -1.0, 1.0)) * half.x, 0.0), m - h.xy, flat_);
		let r = length(to);
		let z = (r - h.w * 4.6) / (0.22 + 0.5 * a);
		let z2 = (r - h.w * 4.6 + 0.85) / (0.2 + 0.4 * a);
		let ring = (exp(-z * z) + 0.5 * exp(-z2 * z2)) * (1.0 - a) * (1.0 - a);
		wave = wave + ring + exp(-r * 1.8) * exp(-h.w * 7.0) * 1.4;
		push = push + to / max(r, 1.0e-3) * ring;
	}

	// The picture behind, bent. A pixel in front of the field is never pulled in.
	let size = vec2<f32>(textureDimensions(back));
	let step = (s.slope * 0.010 + push * 0.012) * fu.k.x * clamp(14.0 / max(far, 2.0), 0.25, 1.0) * size.y * on;
	var at = i.pos.xy + step;
	if (scene_depth(at) < own * 0.995) {
		at = i.pos.xy;
	}
	let behind = max(textureSampleLevel(back, edge, at / size, 0.0).rgb, vec3<f32>(0.0));

	// The light of the field: quiet between the cells' lines, bright at its borders. Capped, so it can never blind.
	let col = f.tint.rgb;
	let mist = smoothstep(0.38, 0.78, s.cloud);
	let life = 0.15 + 0.85 * mist;
	let twinkle = 0.6 + 0.4 * sin(fu.t.x * 1.7 + s.cell * 40.0);
	var e = 0.03 + 0.11 * mist + 0.85 * s.vein + s.line * (0.34 * life + 0.6 * s.vein) + 0.16 * smoothstep(0.84, 1.0, s.cell) * twinkle * life;
	e = e + wave * (0.35 + 0.9 * s.line + 0.4 * s.vein) + fres * 0.8;
	let b = (rim * 1.4 + line * 1.1) * (0.75 + 0.6 * s.vein) + front;
	let light = (e * on + b * max(on, front)) * fu.k.y;
	let hot = clamp(b * 0.5 + s.vein * 0.45 + wave * 0.3, 0.0, 0.8);
	let own_light = mix(col, vec3<f32>(max(col.r, max(col.g, col.b))) * 0.92, hot * hot) * light / (1.0 + 0.38 * light);
	// The glass takes some of the other colours away: the tint stays deep before a bright sky.
	let peak = max(col.r, max(col.g, col.b));
	let glass = mix(vec3<f32>(1.0), 0.46 + 0.50 * col / max(peak, 1.0e-3), (0.55 + 0.25 * mist) * fu.k.z * on);
	var o: FxOut;
	o.c = vec4<f32>((behind * glass + own_light) * cover, cover);
	o.glow = vec4<f32>(own_light * (0.03 + 0.10 * hot) * fu.k.w * cover, 0.0);
	return o;
}
