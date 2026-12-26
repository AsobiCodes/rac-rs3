// The sea of clouds under a city that stands in the sky (cloudsea.rs): a soft, thick layer that rolls and drifts, marched into a small
// picture of its own (colour times cover, cover). feetmist.wgsl lays it over the open sky and lets the feet of the towers sink into it.
struct U { eye: vec4f, f: vec4f, r: vec4f, u: vec4f, grid: vec4f, sun: vec4f, lit: vec4f, dark: vec4f, far: vec4f, shape: vec4f };
@group(0) @binding(0) var<uniform> m: U;
@group(0) @binding(1) var levels: texture_2d<f32>;
@group(0) @binding(2) var lumps: texture_3d<f32>;
@group(0) @binding(3) var turn: sampler;
struct VO { @builtin(position) pos: vec4f, @location(0) uv: vec2f };
@vertex fn vs_full(@builtin(vertex_index) i: u32) -> VO {
	let q = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
	return VO(vec4f(q.x * 2. - 1., 1. - q.y * 2., 0., 1.), q);
}
const REACH: f32 = 24.;
const DEEP: f32 = 20.;
const FLOOR: f32 = 15.;
// Mean height of the layer's top at a place: it follows the feet that end in it.
fn level(at: vec2f) -> f32 {
	let n = vec2f(textureDimensions(levels)) - 1.;
	let q = clamp((at - m.grid.xy) * m.grid.z, vec2f(0.), n - .001);
	let i = vec2i(q);
	let t = q - floor(q);
	let a = mix(textureLoad(levels, i, 0).xy, textureLoad(levels, i + vec2i(1, 0), 0).xy, t.x);
	let b = mix(textureLoad(levels, i + vec2i(0, 1), 0).xy, textureLoad(levels, i + vec2i(1, 1), 0).xy, t.x);
	let l = mix(a, b, t.y);
	return l.y + min(m.shape.x, .6 * max(l.x - l.y, 0.)) + m.shape.y;
}
fn noise(p: vec3f, size: f32, foot: f32) -> vec3f {
	return textureSampleLevel(lumps, turn, p / size, max(log2(foot * 64. / size), 0.)).rgb - .5;
}
// How thick the layer is at `p`, 0 to 1. `foot`: metres one look stands for. `fine` = with the small puffs.
fn vapour(p: vec3f, top: f32, foot: f32, fine: bool) -> f32 {
	let z = p.z - top;
	if (z > REACH) { return 0.; }
	// The effect clock starts again every 512 s: the wind goes round in one large circle.
	let turned_by = m.eye.w * .012271846;
	let w = m.lit.w * vec2f(sin(turned_by), cos(turned_by));
	let q = vec3f(p.xy + w, z);
	let turned = vec3f(.8 * q.x - .6 * q.y, .6 * q.x + .8 * q.y, z);
	let broad = noise(q + vec3f(0., 0., 30. * sin(2. * turned_by)), 640., foot);
	let puff = noise(turned + vec3f(.25 * w.yx, 18. * sin(3. * turned_by)), 180., foot);
	var h = 52. * broad.r + 32. * puff.g;
	if (fine) {
		let small = noise(q.yxz + vec3f(-.5 * w, 9. * cos(5. * turned_by)), 47., foot);
		h += 9. * small.b;
	}
	// Hollows end softly at a floor: the layer is closed everywhere.
	h = h * m.shape.z + FLOOR;
	h = .5 * (h + sqrt(h * h + 49.)) - FLOOR;
	return smoothstep(0., 1., clamp((h - z) / m.shape.w, 0., 1.));
}
// `way`: how far off the layer closes the view, and over how many metres.
struct Out { @location(0) sea: vec4f, @location(1) way: vec2f };
@fragment fn fs_sea(v: VO) -> Out {
	let o = m.eye.xyz;
	let d = normalize(m.f.xyz + (v.uv.x * 2. - 1.) * m.r.xyz + (1. - 2. * v.uv.y) * m.u.xyz);
	let rim = smoothstep(.004, .06, -d.z);
	if (rim <= 0.) { discard; }
	var s0 = level(o.xy);
	var t0 = 0.;
	for (var i = 0; i < 3; i++) {
		t0 = clamp((s0 + REACH - o.z) / d.z, 0., 9000.);
		s0 = level(o.xy + d.xy * t0);
	}
	let t1 = t0 + min((REACH + DEEP) / -d.z, 260. + .5 * t0);
	let s1 = level(o.xy + d.xy * t1);
	let flat_way = length(d.xy);
	let point = t0 * m.sun.w;
	// Long steps to where the layer begins on this ray, then short ones into it.
	let search = i32(m.r.w);
	let wide = (t1 - t0) / f32(search);
	var t = t1 - wide;
	for (var i = 1; i <= search; i++) {
		let at = t0 + wide * f32(i);
		if (vapour(o + d * at, mix(s0, s1, f32(i) / f32(search)), max(.3 * wide * flat_way, point), false) > .004) { t = at - wide; break; }
	}
	// Its very place, or the long steps would show as lines.
	var gap = wide;
	for (var i = 0; i < 5; i++) {
		gap *= .5;
		let at = t + gap;
		if (vapour(o + d * at, mix(s0, s1, clamp((at - t0) / (t1 - t0), 0., 1.)), max(.3 * wide * flat_way, point), false) <= .004) { t = at; }
	}
	// The small puffs reach a little above what the search sees.
	t = max(t - min(3. / -d.z, .5 * wide), t0);
	var dt = max(1.5, .25 * wide);
	var left = 1.;
	var light = 0.;
	var way = 0.;
	var way2 = 0.;
	for (var i = 0; i < i32(m.far.w); i++) {
		let at = t + .5 * dt;
		let p = o + d * at;
		let top = mix(s0, s1, clamp((at - t0) / (t1 - t0), 0., 1.));
		let foot = max(.5 * dt * flat_way, point);
		let s = vapour(p, top, foot, true);
		if (s > .004) {
			// The way to the sun through the layer, and how low in it the place lies.
			var shade = vapour(p + m.sun.xyz * 7., top, max(foot, 3.), false);
			if (m.dark.w > .5) { shade += 1.4 * vapour(p + m.sun.xyz * 19., top, max(foot, 6.), false); } else { shade *= 2.; }
			let up = clamp((p.z - top + 13.) / 30., 0., 1.);
			let c = clamp(exp(-shade) * .6 + .6 * up, 0., 1.);
			let a = left * (1. - exp(-s * dt * .3));
			light += a * c;
			way += a * at;
			way2 += a * at * at;
			left -= a;
			if (left < .01) { break; }
		}
		t += dt;
		dt *= 1.1;
	}
	// What is left lies deeper: closed, in the mean light of what was met.
	let sum = 1. - left;
	light += left * mix(.5, light / max(sum, .02), sum);
	way += left * t;
	way2 += left * t * t;
	var rgb = mix(m.dark.rgb, m.lit.rgb, light);
	rgb = mix(rgb, m.far.rgb, 1. - exp(-t0 / 1700.));
	return Out(vec4f(rgb, 1.) * rim, vec2f(way, clamp(1.6 * sqrt(max(way2 - way * way, 0.)), 2., 60.)));
}
