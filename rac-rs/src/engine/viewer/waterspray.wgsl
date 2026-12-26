// Thrown water (waterspray.rs): drops, the sheet a dive throws up, fine mist. All three show the picture behind them, bent, so they take
// the light of the place without knowing its lamps.
struct U { eye: vec4f, f: vec4f, r: vec4f, u: vec4f, sun: vec4f, size: vec4f };
struct Part { p: vec4f, v: vec4f, look: vec4f, source: vec4f };   // place + half size | velocity + age 0..1 | kind, seed, strength, height of the water | where it was thrown + how much of that water's own colour it has (2 = slime: thick, no foam)
@group(0) @binding(0) var<uniform> m: U;
@group(0) @binding(1) var depth_ms: texture_depth_multisampled_2d;
@group(0) @binding(2) var back: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;
@group(0) @binding(4) var<storage, read> parts: array<Part>;
struct VO { @builtin(position) pos: vec4f, @location(0) q: vec2f, @location(1) z: f32, @location(2) world: vec3f, @location(3) @interpolate(flat) id: u32, @location(4) up: vec2f };
fn project(p: vec3f) -> vec4f {
	let d = p - m.eye.xyz;
	let z = dot(d, m.f.xyz);
	return vec4f(dot(d, m.r.xyz) / m.r.w, dot(d, m.u.xyz) / m.u.w, 0., z);
}
fn hash(x: vec2f) -> f32 { let h = fract(x * vec2f(.1031, .1030)); let k = h.x + h.y + dot(h, h.yx + 33.33); return fract(sin(k * 91.7 + h.x * 47.3) * 437.585); }
fn noise(x: vec2f) -> f32 {
	let i = floor(x); let f = x - i; let s = f * f * (3. - 2. * f);
	return mix(mix(hash(i), hash(i + vec2f(1., 0.)), s.x), mix(hash(i + vec2f(0., 1.)), hash(i + vec2f(1., 1.)), s.x), s.y);
}
@vertex fn vs_part(@builtin(vertex_index) n: u32, @builtin(instance_index) id: u32) -> VO {
	let a = parts[id];
	let q = vec2f(f32(n & 1u) * 2. - 1., f32((n >> 1u) & 1u) * 2. - 1.);
	let rel = a.p.xyz - m.eye.xyz;
	let z = dot(rel, m.f.xyz);
	var long = m.u.xyz;
	var side = m.r.xyz;
	var stretch = 1.;
	if (a.look.x < .5) {
		// A drop is drawn along its way: as long as it moves in 1/50 s, seen from here.
		let see = normalize(rel);
		let across = a.v.xyz - see * dot(a.v.xyz, see);
		let speed = length(across);
		if (speed > .05) { long = across / speed; side = normalize(cross(long, see)); }
		stretch = 1. + min(speed * .016 / a.p.w, 5.);
	}
	// Never thinner than a pixel: farther drops get fainter instead (fs).
	let least = .75 * z * m.u.w * 2. / m.size.y;
	let wide = max(a.p.w, least);
	let p = a.p.xyz + side * q.x * wide + long * q.y * wide * stretch;
	var o: VO;
	o.pos = project(p);
	if (z < .12) { o.pos = vec4f(0., 0., 2., 1.); }
	o.q = q; o.z = z; o.world = p; o.id = id;
	o.up = vec2f(dot(long, m.r.xyz), dot(long, m.u.xyz)) ;
	return o;
}
fn scene_z(at: vec2f) -> f32 {
	let raw = textureLoad(depth_ms, vec2i(at), 0);
	let near = m.f.w; let far = m.sun.w;
	return select(near * far / (far - raw * (far - near)), 1.e6, raw >= 1.);
}
fn behind(at: vec2f, off: vec2f, lod: f32) -> vec3f { return textureSampleLevel(back, smp, clamp(at * m.size.zw + off, vec2f(.001), vec2f(.999)), 0.).rgb; }
fn luma(c: vec3f) -> f32 { return dot(c, vec3f(.2126, .7152, .0722)); }
// The light of the place: a wide look at the picture round the spot, a glint of the sun in it counts little. Everything thrown is a
// share of it (no fixed amounts: the scene's own scale differs from map to map).
fn room(at: vec2f, wide: f32) -> vec3f {
	var s = vec4f(0.);
	for (var k = 0; k < 6; k++) { let a = f32(k) * 1.0472 + .4; let c = behind(at, vec2f(cos(a) * .5625, sin(a)) * wide, 0.); s += vec4f(c, 1.) / (luma(c) + 1.e-4); }
	return s.rgb / s.a;
}
// The water it came out of (opaque water, the sea: `source.w` > 0): its own colour round the place of the throw, as it is lit there, seen past
// what stands in front of it. a = how much of it counts.
fn body(at: vec4f) -> vec4f {
	if (at.w <= 0.) { return vec4f(0.); }
	var s = vec4f(0.);
	for (var k = 0; k < 10; k++) {
		let a = f32(k) * 2.4;
		let q = project(at.xyz + vec3f(cos(a), sin(a), 0.) * (.6 + .16 * f32(k)));
		if (q.w < .12) { continue; }
		let uv = vec2f(q.x, -q.y) / q.w * .5 + .5;
		if (any(uv < vec2f(.002)) || any(uv > vec2f(.998)) || scene_z(uv * m.size.xy) < q.w - .35) { continue; }
		let c = textureSampleLevel(back, smp, uv, 0.).rgb;
		// Slime by its bright parts (the dark ones are shadows and reflections of who jumps in), water evenly.
		s += vec4f(c, 1.) * select(1. / (luma(c) + 1.e-3), luma(c) + 1.e-3, at.w > 1.5);
	}
	if (s.a <= 0.) { return vec4f(0.); }
	return vec4f(s.rgb / s.a, min(at.w, 1.));
}
// Slime: nearly all of its own colour, little shine.
fn goo(a: Part) -> f32 { return select(0., 1., a.source.w > 1.5); }
// White that has taken the water's colour on: `lum` bright, `w.a` of the way to the water's hue.
fn tone(lum: f32, w: vec4f) -> vec3f { return mix(vec3f(lum), min(w.rgb / max(luma(w.rgb), 1.e-3), vec3f(3.)) * lum, .75 * w.a); }
@fragment fn fs_part(v: VO) -> @location(0) vec4f {
	let a = parts[v.id];
	let gone = scene_z(v.pos.xy) - v.z;
	if (gone < 0.) { discard; }
	let d2 = dot(v.q, v.q);
	if (d2 > 1.) { discard; }
	let least = .75 * v.z * m.u.w * 2. / m.size.y;
	let thin = min(1., a.p.w / least); // a drop below a pixel
	let life = a.v.w;
	if (a.look.x < .5) {
		let nz = sqrt(1. - d2);
		let n = normalize(vec3f(v.q, nz));
		// Screen direction of the drop's own axes.
		let up = normalize(v.up + vec2f(0., 1.e-5));
		let ns = vec2f(up.y, -up.x) * n.x + up * n.y;
		// A ball of water shows the picture behind it upside down.
		let bent = -ns * (.012 + .5 * a.p.w / max(v.z * m.u.w, .1)) * vec2f(m.size.y / m.size.x, -1.);
		let own = body(a.source);
		let g = goo(a);
		let through = mix(behind(v.pos.xy, bent, 0.), own.rgb * 1.15, mix(.8, .97, g) * own.a);
		let light = room(v.pos.xy, .035);
		let bright = luma(light);
		let pale = tone(bright, own);
		let rim = pow(1. - nz, 2.2);
		let world_n = normalize(m.r.xyz * ns.x + m.u.xyz * ns.y - m.f.xyz * n.z);
		let see = normalize(v.world - m.eye.xyz);
		let shine = pow(max(dot(reflect(see, world_n), m.sun.xyz), 0.), 60.);
		let sky = smoothstep(-.1, .9, world_n.z);
		let col = through * (1.02 - .45 * rim) + (mix(light, pale, own.a) + pale * .5) * (rim * .42 * sky + .08 * sky + .03) * (1. - .5 * g) + vec3f(bright) * mix(2., .8, g) * shine;
		let fade = (1. - smoothstep(.8, 1., life)) * thin * smoothstep(0., .02, gone + .012);
		let al = fade * (1. - smoothstep(.82, 1., d2)) * .94;
		return vec4f(col * al, al);
	}
	if (a.look.x > 2.5) {
		// A bubble under the water: the foam's own picture (hero_water.wgsl `hwBubbles`: a thin bright rim, faint inside), lit from above.
		let d = sqrt(d2);
		let aa = max(least / max(a.p.w, least), .12);
		let cut = 1. - smoothstep(1. - aa, 1., d);
		let rim = smoothstep(.45, .95, d);
		let up = normalize(v.up + vec2f(0., 1.e-5));
		let ns = vec2f(up.y, -up.x) * v.q.x + up * v.q.y;
		let light = room(v.pos.xy, .035);
		let pale = mix(light, vec3f(luma(light)), .35);
		let through = behind(v.pos.xy, ns * d * .6 * a.p.w / max(v.z * m.u.w, .1) * vec2f(m.size.y / m.size.x, -1.), 0.);
		let spot = 1. - smoothstep(.10, .24, length(v.q - vec2f(-.32, .42)));
		let col = through * (1. - .2 * rim) + pale * (.10 + .85 * rim * (.65 + .35 * ns.y) + 1.1 * spot);
		let al = cut * thin * smoothstep(0., .05, life) * (1. - smoothstep(.9, 1., life)) * smoothstep(.12, .4, v.z) * (.45 + .5 * max(rim, spot));
		return vec4f(col * al, al);
	}
	// Mist: lumps of fine spray, white in the light of the place, soft where they meet a surface.
	let seed = a.look.y * 37.;
	let nn = noise(v.q * 1.7 + seed) * .62 + noise(v.q * 4.3 + seed * 1.7 + life * 1.5) * .38;
	let soft = pow(1. - d2, 1.4) * smoothstep(.24, .78, nn);
	let grow = smoothstep(0., .08, life) * pow(1. - life, 1.6);
	let light = room(v.pos.xy, .05);
	let see = normalize(v.world - m.eye.xyz);
	let back_lit = pow(max(dot(see, m.sun.xyz), 0.), 4.);
	let own = body(a.source);
	let pale = tone(luma(light), own);
	let col = mix(light, pale, own.a) * .55 + pale * (.82 + .3 * back_lit);
	let al = soft * grow * a.look.z * smoothstep(0., .25, gone) * smoothstep(.2, .7, v.z);
	return vec4f(col * al, al);
}

// The sheet: a ring of water that shoots up round the place of the dive, leans outwards, tears into fingers and falls.
const AROUND = 128u;
const UPW = 12u;
fn crown_at(a: Part, u: f32, h: f32) -> vec3f {
	let t = a.v.w; let s = a.p.w; let seed = a.look.y * 61.;
	let ang = u * 6.2831853;
	let dir = vec2f(cos(ang), sin(ang));
	let ring = dir * 2.6 + seed;
	let lump = noise(ring) * .7 + noise(ring * 2.9 + 4.) * .3;
	let finger = (1. - .6 * goo(a)) * (pow(noise(dir * 5.5 + seed * 1.3), 2.) * .6 + noise(dir * 17. + seed) * .22) * (.3 + t);
	// t = 0..1 over the whole flight (waterspray.rs `flight`); the water nearer the lip left faster.
	let lift = 2.7 * s * t * (1. - t);
	let tall = max(lift, 0.) * (.5 + .7 * lump + finger * h * h);
	let lean = dot(dir, a.v.xy) * .06;
	let r = s * (.16 + .42 * sqrt(t + .004) + (.1 + .42 * t) * h * h) * (1. + .16 * (lump - .5)) + lean * h;
	return vec3f(a.p.xy + dir * r, a.look.w + tall * h - .02);
}
@vertex fn vs_crown(@builtin(vertex_index) n: u32, @builtin(instance_index) id: u32) -> VO {
	let a = parts[id];
	let cell = n / 6u; let c = n % 6u;
	let ox = array<u32, 6>(0u, 1u, 0u, 0u, 1u, 1u); let oy = array<u32, 6>(0u, 0u, 1u, 1u, 0u, 1u);
	let u = f32(cell % AROUND + ox[c]) / f32(AROUND);
	let h = f32(cell / AROUND + oy[c]) / f32(UPW);
	var o: VO;
	o.world = crown_at(a, u, h);
	o.pos = project(o.world); o.z = o.pos.w; o.q = vec2f(u, h); o.id = id; o.up = vec2f(0.);
	return o;
}
@fragment fn fs_crown(v: VO) -> @location(0) vec4f {
	let a = parts[v.id];
	let gone = scene_z(v.pos.xy) - v.z;
	if (gone < 0. || v.z < .12) { discard; }
	let t = a.v.w; let seed = a.look.y * 61.;
	let ang = v.q.x * 6.2831853; let dir = vec2f(cos(ang), sin(ang));
	// Streaks run up the sheet; holes open from the lip and grow until only threads are left.
	let run = vec3f(dir * mix(9., 3.6, goo(a)), v.q.y * mix(3.2, 1.6, goo(a)) - t * 5.);
	let streak = noise(vec2f(run.x + run.y * 1.7 + seed, run.z * .55)) * .5 + noise(vec2f(run.x * 2.1 - run.y * 2.3 + seed, run.z * 1.2)) * .5;
	let lace = noise(vec2f(run.x * 4.3 + run.y * 5.1, run.z * 4.1 + seed));
	let open = mix(-.12, .78, smoothstep(.05, .8, t)) + .22 * v.q.y * v.q.y + .4 * smoothstep(.8, 1., v.q.y) - .1 - .15 * goo(a);
	let hold = streak * .72 + lace * .28 - open;
	if (hold < 0.) { discard; }
	let edge = 1. - smoothstep(0., .09, hold);
	var n = normalize(cross(dpdx(v.world), dpdy(v.world)) + vec3f(1.e-9));
	let see = normalize(v.world - m.eye.xyz);
	if (dot(n, see) > 0.) { n = -n; }
	n = normalize(n + (vec3f(streak, lace, .5) - .5) * mix(.9, .5, goo(a)));
	let ns = vec2f(dot(n, m.r.xyz), dot(n, m.u.xyz));
	let own = body(a.source);
	let g = goo(a);
	var through = mix(behind(v.pos.xy, ns * vec2f(m.size.y / m.size.x, -1.) * .035 / max(v.z * .25, .6), 0.), own.rgb * 1.15, mix(.8, .97, g) * own.a);
	through *= mix(1., .8 + .25 * n.z + .2 * streak, g);
	let room_light = room(v.pos.xy, .05);
	let bright = luma(room_light);
	let pale = tone(bright, own);
	let light = mix(room_light, pale, own.a);
	let fres = .04 + .96 * pow(1. - max(dot(n, -see), 0.), 4.);
	let shine = pow(max(dot(reflect(see, n), m.sun.xyz), 0.), 40.);
	let white = (1. - g) * saturate(edge * .8 + .7 * lace * lace * streak + .3 * v.q.y * v.q.y + .35 * smoothstep(.2, .8, t));
	let col = through * (.9 - .25 * fres) + (light * .7 + pale * .25) * fres * mix(.7, .35, g) + (light * .48 + pale * .62) * white + vec3f(bright) * mix(1.3, .5, g) * shine;
	let al = smoothstep(0., .035, hold) * (1. - smoothstep(.8, 1., t)) * mix(.55, .95, saturate(white + fres + g)) * smoothstep(0., .03, gone + .01);
	return vec4f(col * al, al);
}
