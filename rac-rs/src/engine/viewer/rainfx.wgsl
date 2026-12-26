// The rain (rainfx.rs). Streaks in three depths, a far sheet, rings and spray where a drop lands. World places: a drop stays where it is
// while the eye moves or turns. All of it takes the light of the picture round it (as waterspray.wgsl), so it glows before a lit window and
// under a lamp and stays dull in the dark, and nothing is drawn thinner than a pixel, only fainter.
struct U {
	eye: vec4f, f: vec4f, r: vec4f, u: vec4f,       // place + time s | ahead + near | right + tan half width | up + tan half height
	size: vec4f,                                    // picture w h 1/w 1/h
	fall: vec4f,                                    // way of the fall (unit) + strength 0..1
	tint: vec4f,                                    // colour of the game's rain (mean 1) + gain
	going: vec4f,                                   // the eye's own speed m/s + open time of the "camera" s
	roof: vec4f,                                    // map low corner + cell m + 1 = there is a map
	lay: array<vec4f, 3>,                           // box side m, first drop, drops, fall speed m/s
	knob: vec4f,                                    // streaks, landings, half width of a drop m, far plane
	gust: vec4f,                                    // strength 0..1, bands 1/m, band speed m/s, lean
	sheet: vec4f,                                   // ring 0 m, ring 1 m, panels a ring, gain
	look: vec4f,                                    // side of the landing place m, glow of a drop in the dark, waters, haze
	inner: vec4f,                                   // hero's place + 1 = he stands under a roof
	area: vec4f,                                    // where it rains: x0 y0 x1 y1
	edge: vec4f,                                    // m over which it thins out beyond + 1 = `area` counts
	wbox: array<vec4f, 8>, wz: array<vec4f, 2>,     // flat waters: x0 y0 x1 y1 | height
};
@group(0) @binding(0) var<uniform> m: U;
@group(0) @binding(1) var depth_ms: texture_depth_multisampled_2d;
@group(0) @binding(2) var back: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;
@group(0) @binding(4) var roof_tex: texture_2d<f32>;

const RING_LIFE = .62;
const SPRAY_LIFE = .3;
const TAU = 6.2831853;
const WIND = vec2f(.8, .6);   // the gusts go one way over the world, they do not turn with the eye

fn hash3(p: vec3f) -> vec3f {
	var q = fract(p * vec3f(.1031, .1030, .0973));
	q += dot(q, q.yxz + 33.33);
	return fract((q.xxy + q.yxx) * q.zyx);
}
fn vnoise(p: vec2f) -> f32 {
	let i = floor(p); let f = p - i; let s = f * f * (3. - 2. * f);
	return mix(mix(hash3(vec3f(i, 1.)).x, hash3(vec3f(i + vec2f(1., 0.), 1.)).x, s.x),
		mix(hash3(vec3f(i + vec2f(0., 1.), 1.)).x, hash3(vec3f(i + vec2f(1., 1.), 1.)).x, s.x), s.y);
}
fn project(p: vec3f) -> vec4f {
	let d = p - m.eye.xyz;
	return vec4f(dot(d, m.r.xyz) / m.r.w, dot(d, m.u.xyz) / m.u.w, 0., dot(d, m.f.xyz));
}
fn uv_of(c: vec4f) -> vec2f { return vec2f(c.x, -c.y) / c.w * .5 + .5; }
fn scene_z(at: vec2i) -> f32 {
	let raw = textureLoad(depth_ms, clamp(at, vec2i(0), vec2i(m.size.xy) - 1), 0);
	let near = m.f.w; let far = m.knob.w;
	return select(near * far / (far - raw * (far - near)), 1.e6, raw >= 1.);
}
fn luma(c: vec3f) -> f32 { return dot(c, vec3f(.2126, .7152, .0722)); }
// The light round a place of the picture: half of it the even mean (lamps and windows count), half the mean that small bright spots
// hardly change.
fn room(uv: vec2f, wide: f32) -> vec3f {
	var even = vec3f(0.); var calm = vec4f(0.);
	for (var k = 0; k < 8; k++) {
		let a = f32(k) * 2.4; let r = wide * (.35 + .65 * f32(k) / 7.);
		let c = textureSampleLevel(back, smp, clamp(uv + vec2f(cos(a) * m.size.y * m.size.z, sin(a) * .8 - .35) * r, vec2f(.002), vec2f(.998)), 0.).rgb;
		even += c; calm += vec4f(c, 1.) / (luma(c) + 1.e-4);
	}
	return mix(calm.rgb / calm.a, even / 8., .5);
}
// The game's own colour gives the hue, not the brightness.
fn wet(light: vec3f) -> vec3f { return mix(light, vec3f(luma(light)) * vec3f(.92, 1., 1.1), .2) * m.tint.rgb * m.tint.w; }
// The light of a falling drop: that of the place round it, never less than the sky glow every drop catches, so that it shows before a dark
// wall. Before something bright behind it (`there`) only a little is added: a lit window does not turn white.
fn shine(light: vec3f, there: vec3f) -> vec3f {
	// Only near lamps and lit windows a drop really catches light, and in their colour.
	let l = luma(light);
	let own = wet(light) * (.6 + 1.3 * smoothstep(.12, .7, l)) + vec3f(.88, 1., 1.14) * m.tint.rgb * m.look.y;
	return own / (1. + 1.6 * max(luma(there) - .25, 0.));
}
// How much of the rain may lie over what the picture shows `z` m away: little over what is close (he, enemies, crates), all over the far town.
fn clear_view(z: f32) -> f32 { return mix(.3, 1., smoothstep(5., 18., z)); }

fn picture(uv: vec2f) -> vec3f { return textureSampleLevel(back, smp, clamp(uv, vec2f(.002), vec2f(.998)), 0.).rgb; }

fn gust_at(xy: vec2f) -> f32 {
	let f = m.gust.y; let t = m.eye.w;
	let a = (dot(xy, WIND) - t * m.gust.z) * f;
	let b = dot(xy, vec2f(-WIND.y, WIND.x)) * f * .6;
	return clamp(.5 + .36 * sin(a + 1.3 * sin(b + t * .21)) + .14 * sin(a * 2.3 + b * 1.7 + t * .5), 0., 1.);
}
// How much falls at world (x, y), 0..1: the game's strength, the gust there, less towards the end of the rainy part.
fn density(xy: vec2f, g: f32) -> f32 {
	let out = length(max(max(m.area.xy - xy, xy - m.area.zw), vec2f(0.)));
	return saturate(m.fall.w) * (1. - m.gust.x + 2. * m.gust.x * g) * select(1., saturate(1. - out / m.edge.x), m.edge.y > .5);
}
fn fall_at(g: f32) -> vec3f { return normalize(m.fall.xyz + vec3f(WIND * m.gust.w * (g - .35), 0.)); }

fn roof_top(xy: vec2f) -> f32 {
	if (m.roof.w < .5) { return -1.e9; }
	let c = vec2i(floor((xy - m.roof.xy) / m.roof.z));
	let d = vec2i(textureDimensions(roof_tex));
	if (any(c < vec2i(0)) || any(c >= d)) { return -1.e9; }
	return textureLoad(roof_tex, c, 0).r;
}
// Rain between the eye and a hero who stands under a roof would fall through that roof in the picture.
fn shut(p: vec3f) -> bool {
	if (m.inner.w < .5) { return false; }
	let way = m.inner.xyz - m.eye.xyz; let l = length(way);
	return dot(p - m.eye.xyz, way / max(l, .01)) < l + 1.;
}
fn water_at(xy: vec2f) -> f32 {
	var z = -1.e9;
	for (var i = 0u; i < min(u32(m.look.z), 8u); i++) {
		let b = m.wbox[i];
		if (all(xy > b.xy + .2) && all(xy < b.zw - .2)) { z = max(z, m.wz[i / 4u][i % 4u]); }
	}
	return z;
}

struct SO { @builtin(position) pos: vec4f, @location(0) uv: vec2f, @location(1) z: f32, @location(2) @interpolate(flat) c: vec4f };
fn no_s() -> SO { var o: SO; o.pos = vec4f(0., 0., 2., 1.); return o; }

@vertex fn vs_streak(@builtin(vertex_index) n: u32, @builtin(instance_index) id: u32) -> SO {
	var l = 0u;
	if (f32(id) >= m.lay[1].y) { l = 1u; }
	if (f32(id) >= m.lay[2].y && m.lay[2].z > 0.) { l = 2u; }
	let ly = m.lay[l];
	let j = f32(id) - ly.y;
	let h = hash3(vec3f(j, f32(l) * 17. + 3., 5.));
	let hb = hash3(vec3f(j, f32(l) * 13. + 1., 9.));
	let side = vec3f(ly.x, ly.x, ly.x * .75);
	let speed = ly.w * (.8 + .4 * h.x);
	// The box of drops round the eye: their places are the world's, each comes round again behind it.
	let mid = m.eye.xyz + vec3f(0., 0., side.z * .2);
	let rel = (fract((h * side * 7. + m.fall.xyz * speed * m.eye.w - mid) / side) - .5) * side;
	let head = mid + rel;
	let g = gust_at(head.xy);
	if (h.y > density(head.xy, g)) { return no_s(); }
	let flat_way = length(rel.xy);
	let dist = length(head - m.eye.xyz);
	var a = (1. - smoothstep(side.x * .32, side.x * .48, flat_way)) * (1. - smoothstep(side.z * .3, side.z * .5, abs(rel.z))) * smoothstep(.7, 2.4, dist);
	// Nothing before the hero or the middle of the picture, where the crosshair is.
	let see = project(head);
	if (see.w > .15) {
		let at = see.xy / see.w; let he = project(m.inner.xyz + vec3f(0., 0., .9)); let wide = m.u.w / m.r.w;
		a *= mix(1., smoothstep(.1, .34, length(at * vec2f(1. / wide, 1.))), 1. - smoothstep(6., 16., dist));
		if (he.w > .5 && see.w < he.w + .5) { a *= smoothstep(.7, 1.7, length((at - he.xy / he.w) * vec2f(m.r.w, m.u.w)) * he.w); }
	}
	if (l > 0u) { let r = m.lay[l - 1u].x * .3; a *= smoothstep(r * .8, r * 1.2, flat_way); }
	if (a <= .003 || shut(head) || head.z < roof_top(head.xy) + .05 || head.z < water_at(head.xy) + .03) { return no_s(); }
	// Seen while the camera is open: the drop's own way less the eye's.
	var lens = array<f32, 3>(.8, 1.1, 1.7);
	let way = normalize(fall_at(g) + vec3f((hb.xy - .5) * .07, 0.)) * speed - m.going.xyz * .4;   // part of the eye's own speed: all of it lays the rain flat in a turn
	let tail = head - way * m.going.w * lens[l] * (.45 + 1.1 * hb.z * hb.z);
	let ch = project(head); let ct = project(tail);
	if (ch.w <= .15 || ct.w <= .15) { return no_s(); }
	let half = m.size.xy * .5;
	var d = (ch.xy / ch.w - ct.xy / ct.w) * half;
	let long = length(d);
	d = select(vec2f(0., -1.), d / max(long, 1.e-4), long > .01);
	// Near the eye a drop is out of focus: wider, much fainter.
	let blur = 1. - smoothstep(1., 5., dist);
	let px = m.knob.z * (.6 + .8 * hb.y) * (1. + 2.2 * blur) / m.u.w * half.y / ch.w;
	let fine = max(m.size.y / 1080., .75);   // the thinnest streak: about a pixel of a 1080 line picture
	let wide = max(px, select(.95, 1.05, l == 2u) * fine) * (1. + 1.2 * blur);
	var gains = array<f32, 3>(.2, .95, .75);
	let thin = min(px / wide * select(2.2, 5., l == 2u), 1.);
	a *= gains[l] * thin / (1. + 2. * blur);
	let hi = smoothstep(.8, 1., hb.x);
	let q = vec2f(f32(n & 1u) * 2. - 1., f32((n >> 1u) & 1u));
	var c = select(ct, ch, q.y > .5);
	let off = vec2f(-d.y, d.x) * q.x * wide * 2.2 / half;
	var o: SO;
	o.pos = vec4f(c.xy + off * c.w, 0., c.w);
	o.uv = vec2f(q.x * 2.2, q.y);
	o.z = c.w;
	o.c = vec4f(shine(room(uv_of(ch), .11), picture(uv_of(ch))) * (.35 + .65 * hb.y + hi * .6) * m.knob.x, min(a, 1.));
	return o;
}
@fragment fn fs_streak(v: SO) -> @location(0) vec4f {
	let there = scene_z(vec2i(v.pos.xy));
	if (there < v.z) { discard; }
	// Blurred by its speed: soft across, and both ends run out.
	let across = exp(-1.3 * v.uv.x * v.uv.x);
	let along = smoothstep(0., .5, v.uv.y) * (1. - smoothstep(.5, 1., v.uv.y));
	let a = saturate(across * along * v.c.a * clear_view(there));
	return vec4f(v.c.rgb * a, a * .15);
}

// The light in the veil: the mean round the four corners of a coarse net over the picture, run together. Taken round the point itself the veil
// would show a pale second picture of the houses beside it.
fn haze_light(at: vec2f) -> vec3f {
	let net = vec2f(10., 6.);
	let p = at * net - .5; let i = floor(p); let f = p - i; let s = f * f * (3. - 2. * f);
	var sum = vec3f(0.);
	for (var k = 0; k < 4; k++) {
		let c = vec2f(f32(k & 1), f32(k >> 1u));
		let w = select(1. - s.x, s.x, c.x > .5) * select(1. - s.y, s.y, c.y > .5);
		let q = (i + c + .5) / net;
		sum += w * .25 * (picture(q + vec2f(.03, .045)) + picture(q + vec2f(-.045, .03)) + picture(q + vec2f(-.03, -.045)) + picture(q + vec2f(.045, -.03)));
	}
	return sum;
}
struct CO { @builtin(position) pos: vec4f, @location(0) w: vec3f, @location(1) z: f32, @location(2) @interpolate(flat) r: vec2f };
@vertex fn vs_sheet(@builtin(vertex_index) n: u32, @builtin(instance_index) id: u32) -> CO {
	let panels = max(u32(m.sheet.z), 1u);
	let ring = id / panels;
	let rad = select(m.sheet.x, m.sheet.y, ring == 1u);
	let q = vec2f(f32(n & 1u), f32((n >> 1u) & 1u));
	let ang = (f32(id % panels) + q.x + .5 * f32(ring)) * TAU / f32(panels);
	var o: CO;
	o.w = vec3f(m.eye.xy + rad * vec2f(cos(ang), sin(ang)), m.eye.z + mix(-9., 16., q.y));
	o.pos = project(o.w); o.z = o.pos.w; o.r = vec2f(rad, f32(ring));
	return o;
}
// Falling streaks at (x round, z up) m: columns `cw` wide, one streak each `p` m.
fn octave(x0: f32, fw0: f32, z: f32, cw: f32, p: f32, speed: f32, seed: f32, dens: f32) -> f32 {
	let x = x0 / cw; let col = floor(x);
	let h = hash3(vec3f(col, seed, 3.));
	let y = (z + m.eye.w * speed * (.85 + .3 * h.y)) / p + h.z * 7.;
	let hp = hash3(vec3f(col, floor(y), seed + 1.));
	if (hp.x > dens) { return 0.; }
	let line = max(.13, max(fw0 / cw, 1.e-4) * .9);
	let dx = fract(x) - .5 - (h.x - .5) * .6;
	let ph = fract(y); let end = .25 + .3 * hp.y;
	return exp(-(dx * dx) / (line * line)) * min(.13 / line, 1.) * smoothstep(0., .1, ph) * (1. - smoothstep(end * .3, end, ph)) * (.5 + .7 * hp.z);
}
@fragment fn fs_sheet(v: CO) -> @location(0) vec4f {
	let p = v.w; let d = p.xy - m.eye.xy;
	let ang = atan2(d.y, d.x);
	let g = gust_at(p.xy); let fa = fall_at(g);
	let x = ang * v.r.x + dot(fa.xy, vec2f(-sin(ang), cos(ang))) / max(-fa.z, .3) * (p.z - m.eye.z);
	let fw = min(fwidth(x), .5);
	let behind = scene_z(vec2i(v.pos.xy)) - v.z;
	var f = smoothstep(m.eye.z - 9., m.eye.z - 5., p.z) * (1. - smoothstep(m.eye.z + 3., m.eye.z + 13., p.z)) * select(.7, 1., v.r.y > .5) * saturate(behind / 4.);
	if (f <= 0. || p.z < roof_top(p.xy) || p.z < water_at(p.xy) || shut(p)) { discard; }
	let dens = density(p.xy, g) * .55;
	var s: f32;
	if (v.r.y < .5) { s = octave(x, fw, p.z, .05, 2.6, 12., 21., dens) + octave(x + .37, fw, p.z, .083, 3.7, 10.5, 37., dens); }
	else { s = octave(x, fw, p.z, .11, 4., 12., 53., dens) + octave(x + .61, fw, p.z, .17, 5.3, 10.5, 71., dens); }
	// The veil: fine falling threads that run into each other, in slow swathes.
	let swathe = vnoise(vec2f(x * .22 + m.eye.w * .4, p.z * .06 + m.eye.w * .8));
	let threads = .6 * vnoise(vec2f(x * 5.5, p.z * .45 + m.eye.w * 5.)) + .4 * vnoise(vec2f(x * 11. + 7., p.z * .7 + m.eye.w * 8.));
	let haze = m.look.w * density(p.xy, g) * (.25 + 1.5 * swathe) * (.3 + 1.4 * threads);
	let a = saturate((s * m.sheet.w + haze) * f) * clear_view(v.z + behind);
	let at = v.pos.xy * m.size.zw;
	let light = haze_light(at);
	return vec4f(shine(light, picture(at)) * m.knob.x * a, a * .2);
}

struct PO { @builtin(position) pos: vec4f, @location(0) uv: vec2f, @location(1) z: f32, @location(2) @interpolate(flat) c: vec4f, @location(3) @interpolate(flat) k: vec4f };
fn no_p() -> PO { var o: PO; o.pos = vec4f(0., 0., 2., 1.); return o; }
// How far `p` lies behind what the picture shows there (m); 1e9 = not in the picture.
fn behind(p: vec3f) -> f32 {
	let c = project(p);
	if (c.w <= .1) { return 1.e9; }
	let uv = uv_of(c);
	if (any(uv < vec2f(0.)) || any(uv > vec2f(1.))) { return 1.e9; }
	return c.w - scene_z(vec2i(uv * m.size.xy));
}
// The ground the picture shows over world (x, y): down the column from under its roof top; -1e9 = none, or not level (a wall, the hero).
fn ground(xy: vec2f, top: f32) -> f32 {
	let from_z = select(m.eye.z + 1., top + .3, top > -1.e8);
	var last = behind(vec3f(xy, from_z));
	if (last > 0.) { return -1.e9; }
	var z = from_z; var hit = -1.e9;
	for (var s = 1; s <= 12; s++) {
		let at = from_z - f32(s) * .28;
		let b = behind(vec3f(xy, at));
		if (b > 1.e8) { break; }
		if (b >= 0.) { hit = mix(z, at, saturate(-last / max(b - last, 1.e-4))); break; }
		last = b; z = at;
	}
	if (hit < -1.e8) { return hit; }
	for (var q = 0; q < 2; q++) {
		let by = select(vec2f(0., .3), vec2f(.3, 0.), q == 0);
		let dn = behind(vec3f(xy + by, hit - .12));
		if (behind(vec3f(xy + by, hit + .12)) > .03 || dn < -.03 || dn > 1.e8) { return -1.e9; }
	}
	return hit;
}
@vertex fn vs_land(@builtin(vertex_index) n: u32, @builtin(instance_index) id: u32) -> PO {
	let side = m.look.x;
	let h0 = hash3(vec3f(f32(id), 11., 2.));
	let period = .55 + .35 * h0.x;
	let ph = m.eye.w / period + h0.y;
	let age = fract(ph) * period;
	if (age > RING_LIFE) { return no_p(); }
	let h = hash3(vec3f(f32(id), floor(ph) % 4096., 7.));
	let xy = m.eye.xy + (fract((h.xy * side * 7. - m.eye.xy) / side) - .5) * side;
	if (h.z > .55 * density(xy, gust_at(xy))) { return no_p(); }
	let far = length(xy - m.eye.xy);
	let a = (1. - smoothstep(side * .33, side * .5, far)) * smoothstep(.4, 1.2, far);
	let top = roof_top(xy);
	let wz = water_at(xy);
	var z = wz;
	let water = wz > -1.e8 && wz > top - .05 && wz < m.eye.z - .6 && behind(vec3f(xy, wz + .05)) < 0.;
	if (!water) { z = ground(xy, top); if (z < -1.e8 || (m.roof.w > .5 && top > z + .9)) { return no_p(); } }
	let ring = water || h0.z < .86;   // on hard ground most leave a ring in the wet film, a few a spray
	let life = select(SPRAY_LIFE, select(.45, RING_LIFE, water), ring);
	if (age > life || a <= 0.) { return no_p(); }
	let p = vec3f(xy, z + .015);
	if (shut(p)) { return no_p(); }
	let q = vec2f(f32(n & 1u) * 2. - 1., f32((n >> 1u) & 1u) * 2. - 1.);
	let cp = project(p);
	var w = p;
	if (ring) { w += vec3f(q * select(.08 + .13 * h.x, .18 + .26 * h.x, water), 0.); }
	else {
		let r = .075 * (.55 + .9 * h.y);
		let grow = clamp(.012 * m.size.y / max(r * m.size.y / (m.u.w * max(cp.w, .05)), 1.e-3), 1., 1.6);
		w += (m.r.xyz * q.x + vec3f(0., 0., (q.y * .5 + .5) * 1.3)) * r * grow;
	}
	var o: PO;
	o.pos = project(w); o.z = o.pos.w;
	if (o.z < .15) { return no_p(); }
	o.uv = select(vec2f(q.x, q.y * .5 + .5), q, ring);
	o.c = vec4f(shine(room(uv_of(cp), .1), picture(uv_of(cp))) * select(.7, 2.2, ring) * m.knob.y, a);
	o.k = vec4f(select(1., 0., ring), age / life, h.y, atan2(xy.y - m.eye.y, xy.x - m.eye.x));
	return o;
}
@fragment fn fs_land(v: PO) -> @location(0) vec4f {
	let t = v.k.y;
	let fw = max(length(fwidth(v.uv)) * .6, 1.e-4);
	if (scene_z(vec2i(v.pos.xy)) < v.z - .12) { discard; }
	if (v.k.x < .5) {
		// A ripple: each wave has a slope that mirrors the light and a dark one, so it reads as bent water.
		let r = length(v.uv);
		let away = .5 + .5 * dot(v.uv / max(r, 1.e-4), vec2f(cos(v.k.w), sin(v.k.w)));
		let r1 = .1 + .8 * (1. - (1. - t) * (1. - t));
		let w0 = .045 + .05 * t; let w = max(w0, fw);
		let q1 = (r - r1) / w; let q2 = (r - r1 * .55) / w;
		let f1 = pow(1. - t, 1.6) * w0 / w;
		let f2 = pow(1. - t, 2.2) * smoothstep(.1, .3, t) * .55 * w0 / w;
		let edge = 1. - smoothstep(.9, 1., r);
		let light = (exp(-q1 * q1) * f1 + exp(-q2 * q2) * f2) * mix(.22, 1., away * away) * edge;
		let dark = (exp(-(q1 + 1.5) * (q1 + 1.5)) * f1 + exp(-(q2 + 1.5) * (q2 + 1.5)) * f2) * edge;
		let al = saturate(light * v.c.a);
		return vec4f(v.c.rgb * al, saturate(al * .5 + dark * .3 * v.c.a));
	}
	// A spray: fine drops thrown out of the hit, each drawn along its arc, over a faint puff.
	let p = vec2f(v.uv.x, v.uv.y * .65);
	var a = 0.;
	for (var j = 0; j < 7; j++) {
		let s = hash3(vec3f(v.k.z * 91., f32(j), 4.));
		let go = vec2f((s.x - .5) * 1.7, 1. + 1.1 * s.y);
		let c = vec2f(go.x * t, go.y * t - 1.9 * t * t);
		let ax = normalize(vec2f(go.x, go.y - 3.8 * t) + vec2f(1.e-4, 0.));
		let sz = .014 + .016 * s.z; let sw = max(sz, fw);
		let e = vec2f(dot(p - c, ax) / (sw * 2.), dot(p - c, vec2f(-ax.y, ax.x)) / sw);
		a += exp(-dot(e, e)) * min(sz / sw * 1.5, 1.) * step(0., c.y);
	}
	let q = vec2f(p.x / (.18 + .5 * t), p.y / (.1 + .2 * t));
	let mist = exp(-dot(q, q) * 1.6) * (1. - t) * smoothstep(0., .1, t) * .2;
	let al = saturate((a * .7 * (1. - t * t) + mist) * (1. - smoothstep(.85, 1., abs(v.uv.x))) * v.c.a);
	return vec4f(v.c.rgb * al, al * .5);
}
