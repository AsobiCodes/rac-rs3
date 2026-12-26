// The split view's left half from a picture of its own (split_given.rs): the pictures of the two fields the frame lies between, each brought
// to the frame's camera with the frame's own depth, what moves on its own by the frame's motion vectors; then blended by the place between
// the two. Where the two still disagree (something was hidden in one of them) the nearer field's alone.
struct U {
	// rows: a point of the shown camera (right, down, forward, 1) in the camera of the newer / the older picture
	a: array<vec4<f32>, 3>,
	b: array<vec4<f32>, 3>,
	// tangents of half the picture: newer xy, older zw
	tan: vec4<f32>,
	// the shown camera's tangents, near, far
	view: vec4<f32>,
	// place between the fields 0..1, fields per frame inverted (0 = unknown), the older picture is there, depth is there
	m: vec4<f32>,
};
struct Motion {
	inv_cur: mat4x4<f32>,
	cur: mat4x4<f32>,
	prev: mat4x4<f32>,
	sky_inv_cur: mat4x4<f32>,
	sky_cur: mat4x4<f32>,
	sky_prev: mat4x4<f32>,
	size: vec4<f32>,
	misc: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var newer: texture_2d<f32>;
@group(0) @binding(2) var older: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(1) @binding(0) var<uniform> w: Motion;
@group(1) @binding(1) var motion: texture_2d<f32>;
@group(1) @binding(2) var depth: texture_2d<f32>;

struct V { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
	let q = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
	return V(vec4<f32>(q.x * 2.0 - 1.0, 1.0 - q.y * 2.0, 0.0, 1.0), q);
}

fn uv_of(c: vec4<f32>) -> vec2<f32> {
	return vec2<f32>(0.5 + 0.5 * c.x / c.w, 0.5 - 0.5 * c.y / c.w);
}

// motion.wgsl `motion_of`: the part of the vector the camera makes.
fn by_camera(uv: vec2<f32>, d: f32) -> vec2<f32> {
	let sky = d >= 1.0;
	let n = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
	var h = w.inv_cur * n;
	if (sky) { h = w.sky_inv_cur * n; }
	let p = vec4<f32>(h.xyz / h.w, 1.0);
	var c = w.cur * p;
	var q = w.prev * p;
	if (sky) {
		c = w.sky_cur * p;
		q = w.sky_prev * p;
	}
	if (q.w <= 1e-6 || c.w <= 1e-6) { return vec2<f32>(0.0); }
	return uv_of(q) - uv_of(c);
}

fn place(r: array<vec4<f32>, 3>, uv: vec2<f32>, z: f32, t: vec2<f32>) -> vec3<f32> {
	let p = vec4<f32>((uv * 2.0 - 1.0) * u.view.xy * z, z, 1.0);
	let q = vec3<f32>(dot(r[0], p), dot(r[1], p), dot(r[2], p));
	if (q.z <= 0.01) { return vec3<f32>(0.0); }
	return vec3<f32>(q.xy / q.z / t * 0.5 + 0.5, 1.0);
}

fn inside(p: vec3<f32>) -> bool {
	return p.z > 0.5 && all(p.xy >= vec2<f32>(0.0)) && all(p.xy <= vec2<f32>(1.0));
}

// What this frame shows at a place: its own movement in one field (xy) and its distance.
fn look(uv: vec2<f32>) -> vec3<f32> {
	if (u.m.w <= 0.5) { return vec3<f32>(0.0, 0.0, 1.0e5); }
	let dims = vec2<f32>(textureDimensions(depth));
	let q = vec2<i32>(clamp(uv * dims, vec2<f32>(0.0), dims - 1.0));
	let d = textureLoad(depth, q, 0).r;
	var z = 1.0e5;
	if (d < 1.0) { z = clamp(u.view.z * u.view.w / max(u.view.w - d * (u.view.w - u.view.z), 1e-6), u.view.z, 1.0e5); }
	var own = vec2<f32>(0.0);
	if (w.misc.y < 0.5) { own = (textureLoad(motion, q, 0).xy - by_camera((vec2<f32>(q) + 0.5) / dims, d)) * u.m.y; }
	if (dot(own, own) < 1.0e-8) { own = vec2<f32>(0.0); }
	return vec3<f32>(own, z);
}

// Where what stands at `uv` is in the newer / the older picture.
fn there(old: bool, uv: vec2<f32>, l: vec3<f32>) -> vec3<f32> {
	if (old) { return place(u.b, uv + l.xy * u.m.x, l.z, u.tan.zw); }
	return place(u.a, uv - l.xy * (1.0 - u.m.x), l.z, u.tan.xy);
}

// At `p` of that picture something nearer than `z` stands in front: the frame's surface that lands there is looked for.
fn hidden(old: bool, p: vec2<f32>, z: f32) -> bool {
	var s = p;
	for (var k = 0; k < 2; k++) {
		s = clamp(p - (there(old, s, look(s)).xy - s), vec2<f32>(0.0), vec2<f32>(1.0));
	}
	// The console's outline is not ours to the pixel: a PS2 pixel around it counts too.
	let e = vec2<f32>(1.0 / 512.0, 1.0 / 448.0);
	var near = look(s).z;
	near = min(near, min(look(s + vec2<f32>(e.x, 0.0)).z, look(s - vec2<f32>(e.x, 0.0)).z));
	near = min(near, min(look(s + vec2<f32>(0.0, e.y)).z, look(s - vec2<f32>(0.0, e.y)).z));
	return near < z * 0.9;
}

@fragment fn fs(i: V) -> @location(0) vec4<f32> {
	let l = look(i.uv);
	let t = u.m.x;
	let pn = there(false, i.uv, l);
	let po = there(true, i.uv, l);
	let cn = textureSampleLevel(newer, samp, clamp(pn.xy, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
	let co = textureSampleLevel(older, samp, clamp(po.xy, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
	let n_in = inside(pn);
	let o_in = u.m.z > 0.5 && inside(po);
	if (n_in && o_in) {
		let hn = hidden(false, pn.xy, l.z);
		let ho = hidden(true, po.xy, l.z);
		if (hn != ho) { return vec4<f32>(select(cn, co, hn), 0.0); }
		let e = abs(cn - co);
		let k = smoothstep(0.12, 0.35, max(e.r, max(e.g, e.b)));
		return vec4<f32>(mix(co, cn, mix(t, step(0.5, t), k)), 0.0);
	}
	if (o_in) { return vec4<f32>(co, 0.0); }
	// Past the edge of both (a turn; a window wider than the console's picture): its last column for a little way, then black.
	let off = max(abs(pn.xy - 0.5) - 0.5, vec2<f32>(0.0));
	return vec4<f32>(select(vec3<f32>(0.0), cn, pn.z > 0.5 && max(off.x, off.y) < 0.06), 0.0);
}
