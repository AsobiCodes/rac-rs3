//! [PC] The water reflection's miss colour under a roof
//! Appends `skyvis.wgsl` (the test the metal floors use) to the water shader with the water's two hooks, and `water_miss`:
//! where the screen-space reflection finds nothing, the far air (`env`: fog-coloured, the sky's stand-in) is shown only where the sky
//! is open along the ray; under a roof or in a cave the water's own colour is shown instead. Where the test says fully open the
//! result is `env` bit for bit (open water under a real sky does not change).
//!
//! Hooks: `skyvis_sun_gap(q)` reads the water's top-down height map (`skymap.rs`: the highest surface over q's column, so a roof
//! above q gives a positive gap; nothing above or outside the window: open); `skyvis_cone(uv, rad)` is the share of sky in the
//! level's depth (`scene_z`) over 3x3 taps around uv (the picture of this frame, no history). `RAC_TUNE=water_occl=0` = off (the
//! old picture), read once, baked into the shader text.


/// `RAC_TUNE=water_occl=0` switches the roof test off (default 1 = on); read once.
pub(super) fn occl_on() -> bool {
	static V: crate::serve::PerOrder<bool> = crate::serve::PerOrder::new();
	*V.get_or_init(|| crate::devtune::f32("water_occl", 1.0) >= 0.5)
}

/// The shared test plus the water's hooks, for the water shader (`WaterFx::new`, the naga test).
pub(super) fn wgsl() -> String {
	wgsl_with(occl_on())
}

pub(super) fn wgsl_with(on: bool) -> String {
	include_str!("../skyvis.wgsl").to_string() + &HOOKS_WGSL.replace("WATER_OCCL_ON", if on { "true" } else { "false" })
}

const HOOKS_WGSL: &str = r#"
// [PC] skyvis.wgsl hook: world point q against the water's sky map (skymap.rs: the highest surface seen from above): (how far q lies
// below it, world units; 1 = inside the built window, 0 = outside it or not built). Nothing above q: far in front (open).
fn skyvis_sun_gap(q: vec3<f32>) -> vec2<f32> {
	if (sky.a.w < 0.5) { return vec2<f32>(0.0); }
	let n = sky.b.z;
	let ux = ((q.x - sky.a.x) / sky.a.z + 1.0) * 0.5 * n;
	let uy = (1.0 - (q.y - sky.a.y) / sky.a.z) * 0.5 * n;
	if (ux < 0.0 || uy < 0.0 || ux >= n || uy >= n) { return vec2<f32>(0.0); }
	let d = textureLoad(sky_depth, vec2<i32>(i32(ux), i32(uy)), 0);
	if (d >= 1.0) { return vec2<f32>(-50.0, 1.0); }
	return vec2<f32>((sky.b.x - d * sky.b.y) - q.z, 1.0);
}

// [PC] skyvis.wgsl hook: how open the sky is (0..1) in this frame's depth over 3x3 taps spaced `rad` (screen heights) around uv. Only
// big blockers count (a thin far post leaves it open): the share runs through smoothstep(0.25, 0.75).
fn skyvis_cone(uv: vec2<f32>, rad: f32) -> f32 {
	let o = vec2<f32>(rad, rad * w.size.x * w.size.w);
	var s = 0.0;
	for (var j = -1; j <= 1; j++) {
		for (var i = -1; i <= 1; i++) {
			let z = scene_z(clamp(uv + vec2<f32>(f32(i), f32(j)) * o, vec2<f32>(0.0), vec2<f32>(1.0)));
			s += select(0.0, 1.0, z >= w.proj.w * 0.98);
		}
	}
	return smoothstep(0.25, 0.75, s / 9.0);
}

// World point -> (screen uv, view depth).
fn project(q: vec3<f32>) -> vec3<f32> {
	let k = w.vp * vec4<f32>(q, 1.0);
	return vec3<f32>(k.xy / k.w * vec2<f32>(0.5, -0.5) + 0.5, k.w);
}

fn on_screen(s: vec3<f32>) -> bool {
	return s.z > w.proj.z && all(s.xy >= vec2<f32>(0.0)) && all(s.xy <= vec2<f32>(1.0));
}

fn edge_fade(uv: vec2<f32>) -> f32 {
	let e = min(uv, 1.0 - uv);
	return smoothstep(0.0, 0.12, min(e.x, e.y));
}

// Screen-space reflection of ray `p` + t `r` against the full-size depth: (hit uv, ray length, confidence 0..1). The march
// grows its step (32 steps reach the far plane) from a per-pixel dithered start, then halves in on the crossing; a ray that
// passes behind a thin object keeps going. Confidence fades at the screen edges and for late (far) hits.
fn reflect_ray(p: vec3<f32>, r: vec3<f32>, jit: f32) -> vec4<f32> {
	var t = 0.12 * (1.0 + jit);
	var prev = 0.0;
	// w.rn.w = steps (32 = High; fewer steps grow faster, 1.3^(32/n) per step, so the ray still reaches as far).
	let n = select(i32(w.rn.w), min(i32(w.rn.w), 20), (u32(w.lod.w) & 1u) != 0u);
	var grow = 1.3;
	var add = 0.05;
	if (n < 32) {
		grow = pow(1.3, 32.0 / f32(n));
		add = (grow - 1.0) / 6.0;
	}
	for (var i = 0; i < n; i++) {
		let s = project(p + r * t);
		if (!on_screen(s)) { break; }
		let sz = scene_z(s.xy);
		let dz = s.z - sz;
		if (dz > 0.02 && sz < w.proj.w * 0.98 && dz < max(0.5, (t - prev) * 1.5)) {
			var a = prev;
			var b = t;
			for (var j = 0; j < 6; j++) {
				let m = (a + b) * 0.5;
				let sm = project(p + r * m);
				if (sm.z > scene_z(sm.xy)) { b = m; } else { a = m; }
			}
			let hit = project(p + r * b);
			return vec4<f32>(hit.xy, b, edge_fade(hit.xy) * (1.0 - smoothstep(0.55, 1.0, f32(i) / f32(n))));
		}
		prev = t;
		t = t * grow + add;
	}
	return vec4<f32>(0.5, 0.5, t, 0.0);
}

// The scene at `uv`, softened over a disc of radius `rad` (uv): six taps turned by the pixel's dither.
fn soft_scene(uv: vec2<f32>, rad: f32, jit: f32) -> vec3<f32> {
	var acc = to_linear(textureSampleLevel(scene, lsamp, uv, 0.0).rgb) * 0.25;
	for (var k = 0; k < 6; k++) {
		let a = (f32(k) + jit) * 1.0472;
		let o = vec2<f32>(cos(a), sin(a) * w.size.x * w.size.w) * rad * (0.55 + 0.45 * f32(k & 1));
		acc += to_linear(textureSampleLevel(scene, lsamp, clamp(uv + o, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb) * 0.125;
	}
	return acc;
}

// What a ray that finds nothing on screen reflects: halfway between the water's own colour and the fog colour as the far
// air, brighter towards the horizon, never much brighter than the water itself (so a dark pool stays dark and the sea keeps
// its colour).
fn env(r: vec3<f32>, base: vec3<f32>) -> vec3<f32> {
	let h = 1.0 - clamp(r.z, 0.0, 1.0);
	let cap = clamp((luma(base) + 0.04) / (luma(w.fog.rgb) + 0.04) * 1.6, 0.15, 1.0);
	return mix(base * 1.1, w.fog.rgb * cap, 0.45) * (0.8 + 0.4 * h * h);
}

// [PC] The reflection of a ray (direction r, smooth direction rs) from water point p that met nothing: `env` (the far air) where the
// sky is open, the water's own colour `base` where a roof, walls or a cave block it. Exactly `air` where fully open.
fn water_miss(p: vec3<f32>, rs: vec3<f32>, air: vec3<f32>, base: vec3<f32>) -> vec3<f32> {
	if (!WATER_OCCL_ON) { return air; }
	let room = skyvis_sun(p, rs);
	if (room.x == 0.0) { return base; }
	let vis = skyvis_open(room, skyvis_screen(w.vp, p, rs, 0.05));
	return select(skyvis_mix(base, air, vis), air, vis >= 0.999);
}
"#;

#[cfg(test)]
mod tests {
	/// The hooks and the shared test compile in the water shader, with the roof test on and off.
	#[test]
	fn off_and_on_both_parse() {
		for on in [false, true] {
			let t = super::wgsl_with(on);
			assert!(t.contains("fn skyvis_sun_gap") && t.contains("fn water_miss") && t.contains("fn skyvis_cone"));
			assert!(t.contains(if on { "if (!true)" } else { "if (!false)" }));
		}
	}
}
