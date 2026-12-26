// Feet that fade into the sky (feetmist.rs). One pass over the scene, blended: what stands below the solid height of its place gives
// way to the sky behind it, all of it at the foot. The edge of the haze drifts a little.
struct U { eye: vec4f, f: vec4f, r: vec4f, u: vec4f, grid: vec4f, look: vec4f, more: vec4f };
@group(0) @binding(0) var<uniform> m: U;
@group(0) @binding(1) var depth_ms: texture_depth_multisampled_2d;
@group(0) @binding(2) var levels: texture_2d<f32>;
@group(0) @binding(3) var sky: texture_2d<f32>;
@group(0) @binding(4) var smooth_s: sampler;
// The sea of clouds (cloudsea.wgsl): colour times cover, cover; how far off it closes the view, over how many metres.
@group(0) @binding(5) var clouds: texture_2d<f32>;
@group(0) @binding(6) var way: texture_2d<f32>;
struct VO { @builtin(position) pos: vec4f, @location(0) uv: vec2f };
@vertex fn vs_full(@builtin(vertex_index) i: u32) -> VO {
	let q = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
	return VO(vec4f(q.x * 2. - 1., 1. - q.y * 2., 0., 1.), q);
}
// (height from which a piece is solid, height where it is gone) at a place of the plan.
fn sea(at: vec2f) -> vec2f {
	let n = vec2f(textureDimensions(levels)) - 1.;
	let q = clamp((at - m.grid.xy) * m.grid.z, vec2f(0.), n - .001);
	let i = vec2i(q);
	let t = q - floor(q);
	let a = mix(textureLoad(levels, i, 0).xy, textureLoad(levels, i + vec2i(1, 0), 0).xy, t.x);
	let b = mix(textureLoad(levels, i + vec2i(0, 1), 0).xy, textureLoad(levels, i + vec2i(1, 1), 0).xy, t.x);
	return mix(a, b, t.y);
}
fn seeds(k: vec4u) -> vec4f {
	var v = (k ^ (k >> vec4u(16u))) * vec4u(0x7feb352du);
	v = (v ^ (v >> vec4u(15u))) * vec4u(0x846ca68bu);
	return vec4f(v) * 2.32830643e-10;
}
// Soft lumps, -.5 to .5.
fn lump(q: vec3f) -> f32 {
	let a = vec3u(vec3i(floor(q)));
	let t = fract(q);
	let s = t * t * (3. - 2. * t);
	let h = a.x * 0x9e3779b9u + a.y * 0x85ebca6bu + a.z * 0xc2b2ae35u;
	let key = vec4u(h) + vec4u(0u, 0x9e3779b9u, 0x85ebca6bu, 0x24234424u);
	let c = mix(seeds(key), seeds(key + vec4u(0xc2b2ae35u)), s.z);
	return mix(mix(c.x, c.y, s.x), mix(c.z, c.w, s.x), s.y) - .5;
}
// Less than one step of the picture's colours, so that the soft clouds show no contour lines.
fn grain(at: vec2f) -> vec4f {
	return vec4f(vec3f(fract(52.9829189 * fract(dot(at, vec2f(.06711056, .00583715)))) - .5) / 255., 0.);
}
@fragment fn fs_mist(v: VO) -> @location(0) vec4f {
	let raw = textureLoad(depth_ms, vec2i(v.pos.xy), 0);
	let over = m.more.x > .5;
	if (raw >= 1. && !over) { discard; }
	var white = vec4f(0.);
	if (over) { white = textureSampleLevel(clouds, smooth_s, v.uv, 0.); }
	if (raw >= 1.) {
		if (white.a < .002) { discard; }
		return white + grain(v.pos.xy);
	}
	let near = m.f.w;
	let far = m.r.w;
	let p = m.eye.xyz + (m.f.xyz + (v.uv.x * 2. - 1.) * m.r.xyz + (1. - 2. * v.uv.y) * m.u.xyz) * (near * far / (far - raw * (far - near)));
	var sunk = 0.;
	if (white.a > .002) {
		let far_off = textureSampleLevel(way, smooth_s, v.uv, 0.).xy;
		sunk = white.a * smoothstep(-1.2, 1.2, (distance(p, m.eye.xyz) - far_off.x) / max(far_off.y, 1.));
	}
	if (p.z > m.grid.w && sunk < .002) { discard; }
	let l = sea(p.xy);
	// (sea) Some pieces end where their fading strip begins: the haze starts a little above the solid height and is thick just below it;
	// a long strip (towers) keeps more of its own length.
	let strip = max(l.x - l.y, 1.);
	let top = l.x + min(.5 * strip + 1., m.look.z);
	let high = top - l.x + 1. + .5 * max(strip - 9., 0.);
	// The effect clock starts again every 512 s: the wind goes round in one large circle, a metre a second or less.
	let w = 81.487 * vec2f(sin(m.eye.w * .012271846), cos(m.eye.w * .012271846));
	let size = 3. / clamp(strip, 6., 40.);
	let turned = vec3f(.8 * p.x - .6 * p.y, .6 * p.x + .8 * p.y, p.z);
	let b = lump(vec3f(p.xy + .8 * w, 1.6 * p.z + .2 * w.x) * .16 * size) + .5 * lump(vec3f(turned.xy - w.yx, 1.6 * p.z + .3 * w.y) * .4 * size);
	let deep = (top - p.z) / high + m.look.x * b;
	var a = smoothstep(0., 1., clamp(deep * m.look.y, 0., 1.));
	if (m.look.w > .5) {
		// Each foot for itself (feetmist_near.rs), as the game's own strip: solid at its top, gone at its foot, evenly in between.
		// The drift bends the slope between its two ends and moves neither: no edge above, nothing left below.
		let tall = strip * (1. + m.look.z);
		let even = clamp((l.y + tall - p.z) / tall * m.look.y, 0., 1.);
		a = clamp(even + 4. * m.look.x * b * even * (1. - even), 0., 1.);
	}
	if (p.z > m.grid.w) { a = 0.; }
	a = max(a, sunk);
	if (a < .002) { discard; }
	// What stands behind: the sky, and the sea of clouds before it.
	return vec4f((textureSampleLevel(sky, smooth_s, v.uv, 0.).rgb * (1. - white.a) + white.rgb) * a, a) + a * grain(v.pos.xy) * f32(over);
}
