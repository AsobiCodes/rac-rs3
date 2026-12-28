//! [b22 X2, R3-17] The world layers the GS captured (the nanotech orb's crystal, glows: engine `gsfull/layer_tris.rs`) as world-space
//! triangles for the engine's particle draw, at the window's resolution, depth-tested against the native world.
//! World layers
//! and effect-program records share the same world draw. Unmatched records stay with the GS overlay.
//! The only setter is `enable` (lib.rs, before the GS pipe starts), pack-gated: R&C1 / R&C2 never reach it. `RAC3_LAYERS=0` = old.

use crate::addrs::View;
use crate::fx_motion::{Billboard, History};
use rac_engine::gsfull::layer_tris::LayerTri;
#[cfg(test)]
use rac_engine::gsfull::{fx_native::WVert, layer_tris::LayerVert};
use rac_engine::viewer::gpu::layer_fx::{WorldTri, projection::{Held, HeldBounds, Projection}};
use rac_engine::viewer::Gpu;

use rac_engine::viewer::gpu::layer_fx::stream::{Capture, Stream, Update};

mod prior;
pub(crate) use prior::want_prior;

pub fn enable(native: bool) {
	Capture::with_switches("RAC3_LAYERS", "RAC3_FXNATIVE").install(native);
	// [b75 FX] R&C3 draws its mobies before the effect program: effect sprites keep their GS depth (G10, q0314). RAC3_FX_GSDEPTH=0 = the
	// R&C2 emitter pull. [b75 FX2] OFF by default: on the fo_fx exe of 02:47 neither GS-depth mode is closer to the PS2 than the emitter pull
	// in 7 effect saves
	// and q0314's wash is gone on this tree without it. Opt-in:
	// RAC3_FX_GSDEPTH=1 = the GS depth only pushes back (`GS_BACK`), =2 = every corner at its GS depth (b75 FX).
	use rac_engine::viewer::gpu::layer_fx::projection::{set_gs_depth, GS_BACK, GS_FULL};
	set_gs_depth(match std::env::var("RAC3_FX_GSDEPTH").as_deref().map(str::trim) {
		Ok("1") => GS_BACK,
		Ok("2") => GS_FULL,
		_ => 0,
	});
}

// G7, PAL dive q32/33. The engine exhaust is a red additive 64x64
// effect (GSPIX 270,219). The haze sprites over it are submitted later.
// Keep it in the native scene, before the translucent cloud quads.
pub fn before_haze(level: usize, tri: &WorldTri) -> bool {
	level == 9 && tri.effect && tri.tex.w == 64 && tri.tex.h == 64
		&& tri.col.iter().all(|c| c[0] > 0.9 && c[1] == 0.0 && c[2] == 0.0)
}

fn projection(v: &View, offset: f32) -> Projection {
	Projection { eye: v.eye, basis: v.basis, fx: v.fx, fy: v.fy, half: v.half, offset, held: None }
}

pub fn hero_group(sh: &crate::shared::Shared, field: u64) -> Vec<[f32; 4]> {
	let Ok(s) = sh.native.lock() else { return Vec::new() };
	let Some((_, list)) = s.mobies.iter().rev().find(|(f, _)| *f <= field) else {
		return Vec::new();
	};
	hero_spheres(list)
}

fn hero_spheres(list: &[crate::scene::MobyRec]) -> Vec<[f32; 4]> {
	let Some(h) = list.iter().filter(|m| m.addr != 0 && m.class == m.hdr).min_by_key(|m| m.addr) else {
		return Vec::new();
	};
	let mut spheres = vec![[h.pos[0], h.pos[1], h.pos[2], 1.1]];
	spheres.extend(
		list.iter()
			.filter(|m| m.addr > h.addr && m.class == m.hdr && (0..3).map(|k| (m.pos[k] - h.pos[k]).powi(2)).sum::<f32>() <= 1.6 * 1.6)
			.take(8)
			.map(|m| [m.pos[0], m.pos[1], m.pos[2], 0.7]),
	);
	spheres
}

/// The weapon in the hand as a box, if one of these sprites is near it. Its class lies in the held-weapon buffer of the boot data.
fn held(sh: &crate::shared::Shared, field: u64, eye: [f32; 3], tris: &[LayerTri], bounds: Option<&mut HeldBounds>) -> Option<Held> {
	if rac_engine::devtune::f32("fx_held", 1.) < 0.5 {
		return None;
	}
	let (m, class) = {
		let s = sh.native.lock().ok()?;
		let list = &s.mobies.iter().rev().find(|(f, _)| *f <= field)?.1;
		let m = nearby_held(list, eye, tris)?.clone();
		let class = s.moby_classes.iter().find(|c| c.hdr == m.hdr)?.class.clone();
		(m, class)
	};
	held_box(&m, &class, bounds)
}

fn nearby_held<'a>(list: &'a [crate::scene::MobyRec], eye: [f32; 3], tris: &[LayerTri]) -> Option<&'a crate::scene::MobyRec> {
	let near = |m: &crate::scene::MobyRec| tris.iter().filter(|t| t.depth).filter_map(|t| t.world)
		.any(|w| (0..3).map(|k| (eye[k] + w[0].p[k] - m.pos[k]).powi(2)).sum::<f32>() < 1.5 * 1.5);
	list.iter().find(|m| m.class == m.hdr && crate::addrs_moby::BOOT_DATA.contains(&m.hdr) && near(m))
}

fn held_box(m: &crate::scene::MobyRec, class: &std::sync::Arc<rac_formats::mobies::MobyClass>, bounds: Option<&mut HeldBounds>) -> Option<Held> {
	let k = m.scale / class.scale.max(1e-6);
	let axes = m.rows.map(|r| r.map(|x| x * k));
	if let Some(cache) = bounds {
		return cache.place(m.pos, axes, class, m.pose.as_ref());
	}
	match &m.pose {
		Some(p) => Held::new(m.pos, axes, &rac_formats::anim::skin(class, p).0),
		None => Held::new(m.pos, axes, &class.mesh.positions),
	}
}

// Only sprites with one shared anchor face the display camera. Lines, ribbons
// and ground rings keep their orientation in the captured field.
fn billboard(v: &Projection, t: &LayerTri, hero: &[[f32; 4]]) -> Option<Billboard> {
	let w = t.world?;
	let rel = w[0].p;
	if !w.iter().all(|c| c.p == rel) || !w.iter().any(|c| c.off != [0.; 2]) {
		return None;
	}
	let centre = std::array::from_fn(|k| v.eye[k] + rel[k]);
	let offset = v.offsets(rel, t.depth, hero);
	let corners = w.map(|c| offset(c.off));
	// [b75 FX] Each corner at its GS depth (engine `Projection::gs_pull`, on for R&C3 by `enable`), else the emitter pull.
	let pull = std::array::from_fn(|i| v.corner_pull(rel, corners[i].0, t.v[i].z, t.depth, corners[i].1));
	Some(Billboard { centre, xy: corners.map(|c| c.0), pull })
}

#[cfg(test)]
fn world(tris: &[LayerTri], v: &View, hero: &[[f32; 4]], offset: f32) -> (Vec<WorldTri>, Vec<Option<Billboard>>) {
	place(tris, v, hero, None, offset, &mut History::default(), 0, &mut Vec::new())
}

fn project_one(camera: &Projection, t: &LayerTri, hero: &[[f32; 4]], fast: bool) -> Option<(WorldTri, Option<Billboard>)> {
	// Different signed zeroes compare equal as billboard anchors but
	// must still use each corner's original arithmetic for placement.
	let common = t.world.as_ref().filter(|w| fast &&
		w.iter().all(|c| c.p.map(f32::to_bits) == w[0].p.map(f32::to_bits))
			&& w.iter().any(|c| c.off != [0.; 2]));
	if let Some(record) = common {
		camera.sprite(t, hero).map(|(w, xy, pull)| {
			let rel = record[0].p;
			let centre = std::array::from_fn(|k| camera.eye[k] + rel[k]);
			(w, Some(Billboard { centre, xy, pull }))
		})
	} else {
		camera.triangle(t, hero).map(|w| (w, billboard(camera, t, hero)))
	}
}

fn place(tris: &[LayerTri], v: &View, hero: &[[f32; 4]], held: Option<Held>, offset: f32, history: &mut History, field: u64, sources: &mut Vec<Option<(u8,u64)>>) -> (Vec<WorldTri>, Vec<Option<Billboard>>) {
	let camera = Projection { held, ..projection(v, offset) };
	sources.clear();
	let (mut world, mut boards) = history.buffers(tris.len());
	let fast = rac_engine::devtune::f32("packet_share", 0.) > 0.5;
	let trace = rac_engine::gsfull::gs::trace32(field);
	if trace { eprintln!("E32 placed f={field} layers={}",tris.len()); }
	let project = |t: &LayerTri| project_one(&camera, t, hero, fast);
	if !trace && rac_engine::devtune::f32("packet_match", 0.) > 0.5 {
		history.placement.place(tris, &mut world, &mut boards, sources, project);
	} else {
		for (i,t) in tris.iter().enumerate() {
			if let Some((w, sprite)) = project(t) {
				if trace { eprintln!("E32 layer f={field} layer={i} world={} tex={:016x} {}x{} xyz={:?} xy={:?} uv={:?} rgba={:?} fx={} add={} depth={} replace={} zw={}",
					world.len(),w.id,w.tex.w,w.tex.h,w.pos,t.v.map(|v|[v.px,v.py]),w.uv,w.col,w.effect,w.additive,w.depth,w.replace,w.zwrite); }
				sources.push(t.lash_source);
				world.push(w);
				boards.push(sprite);
			}
		}
	}
    if trace || std::env::var_os("RAC3_WFXLOG").is_some() {
        let mut counts = std::collections::BTreeMap::new();
        let mut some = 0usize;
        for &(slot, alpha) in sources.iter().flatten() {
            *counts.entry((slot, alpha)).or_insert(0usize) += 1;
            some += 1;
        }
        let pairs = counts.iter().map(|(&(slot, alpha), n)| format!("({slot:02x},{alpha:x})={n}")).collect::<Vec<_>>().join(" ");
        eprintln!("[lash sources] field {field} Some {some} None {} {pairs}", sources.len() - some);
    }
	(world, boards)
}

/// What the engine holds until a new field replaces it.
#[derive(Default)]
pub struct Layers {
	stream: Stream,
	held_bounds: HeldBounds,
	/// This field's placed layers, handed to the engine by `apply` (see there).
	history: History,
	sources: Vec<Option<(u8,u64)>>,
	bodies: crate::fx_carriers::Bodies,
	trails: crate::swing_trail::Trails,
	/// The eye of the picture being made.
	eye: Option<[f32; 3]>,
}

impl Layers {
	/// Place a new field once. Redraws between fields reuse world vertices with the latest camera.
	pub fn receive(
		&mut self,
		g: &mut Gpu,
		layers: Option<(bool, bool, Vec<LayerTri>)>,
		view: Option<&View>,
		sh: &crate::shared::Shared,
		field: u64,
	) {
		let Some((overlay, frozen, mut tris)) = layers else { return };
		if !frozen {
			self.trails.follow(sh, field.saturating_sub(crate::field_lag::mobies()));
			self.trails.hide(field, &mut tris);
		}
		let hero = if view.is_some() && !tris.is_empty() && !frozen {
			hero_group(sh, field.saturating_sub(crate::field_lag::mobies()))
		} else {
			Vec::new()
		};
		if crate::fx_carriers::on() {
			let _span = rac_engine::viewer::profile::span("packet_carriers");
			let at = field.saturating_sub(crate::field_lag::mobies());
			let (old, new) = sh.native.lock().map_or((None, None), |s| {
				let list = |k: u64| s.mobies.iter().rev().find(|(f, _)| *f == k).map(|(_, l)| l.clone());
				(at.checked_sub(1).and_then(list), list(at))
			});
			self.bodies.update(at, old.as_ref().map(|l| &l[..]), new.as_ref().map(|l| &l[..]));
		} else {
			self.bodies.now.clear();
		}
		let held_span = rac_engine::viewer::profile::span("packet_held");
		let fast = rac_engine::devtune::f32("packet_share", 0.) > 0.5;
		let held = view.filter(|_| !tris.is_empty() && !frozen).and_then(|v| held(sh, field.saturating_sub(crate::field_lag::mobies()), v.eye, &tris, fast.then_some(&mut self.held_bounds)));
		drop(held_span);
		let target = field.saturating_sub(crate::field_lag::view());
		let pool = sh.native.lock().ok().and_then(|s| s.bursts.iter().rev().find(|(f, _)| *f == target).map(|(_, p)| p.clone()));
		let rain: &[[[f32; 3]; 2]] = pool.as_ref().map_or(&[], |p| &p.rain);
		if !frozen {
			crate::rain::tell(g, rain, crate::ground::hero());
		}
		self.update(g, overlay, frozen, &tris, view, (&hero, held, pool.as_ref().map_or(&[], |p| &p.water), pool.as_ref().map_or(&[], |p| &p.loose), rain), field);
	}

	/// Build the smoke input from the exact triangles that will be shown.
	pub fn prepare(&mut self, g: &mut Gpu, shown: Option<&View>, sh: &crate::shared::Shared) -> crate::fx_smoke::Batch {
		self.history.at(shown, crate::smooth::fraction());
		self.eye = shown.map(|v| v.eye);
		if !crate::fx_smoke::enabled() && !crate::fire_puffs::enabled() { return Default::default(); }
		let Some(field) = self.history.field() else { return Default::default() };
		let target = field.saturating_sub(crate::field_lag::view());
		let pool = sh.native.lock().ok().and_then(|s| s.bursts.iter().rev().find(|(f,_)| *f == target).map(|(_,p)| p.clone()));
		let Some(p) = pool.filter(|p| !p.smoke.is_empty()) else { return Default::default() };
		crate::fx_smoke::Batch::prepare(g, self.history.placed(), self.history.boards(), &p.smoke)
	}

	/// set_particles clears the layers, so restore untouched triangles afterwards.
	pub fn apply(&mut self, g: &mut Gpu, smoke: &crate::fx_smoke::Batch) {
		g.wfx.lash_sources(&self.sources);
		let trail = self.trails.at(self.eye, crate::smooth::fraction());
		smoke.finish(g, self.history.placed(), trail);
	}

	/// A new GS frame: `overlay` / `frozen` as in `gsfull::Frame`; `tris` its layers; `view` the camera the picture was drawn with, if the
	/// engine draws the level's world (else the layers would hang in front of nothing).
	pub fn update(
		&mut self,
		g: &mut Gpu,
		overlay: bool,
		frozen: bool,
		tris: &[LayerTri],
		view: Option<&View>,
		(hero, held, water, loose, rain): (&[[f32; 4]], Option<Held>, &[[f32; 3]], &[[f32; 3]], &[[[f32; 3]; 2]]),
		field: u64,
	) {
		match self.stream.update(g.level as u32, overlay, frozen, view) {
			Update::Place { view: v, reset } => {
				if reset { self.history = History::default(); }
				let placing = rac_engine::viewer::profile::span("packet_place");
				let (mut w, mut sprites) = place(tris, v, hero, held, rac_engine::gsfull::layer_tris::z_offset_for(field), &mut self.history, field, &mut self.sources);
				drop(placing);
				let filtering = rac_engine::viewer::profile::span("packet_filter");
				crate::blast_layers::filter(field, &mut w, &mut sprites, &mut self.sources);
				crate::water_fx::filter(field, water, &mut w, &mut sprites, &mut self.sources);
				crate::rain::filter(rain, &mut w, &mut sprites, &mut self.sources);
				crate::weapon_shape::filter(loose, &mut w, &mut sprites, &mut self.sources);
				crate::barriers::filter(&mut w, &mut sprites, &mut self.sources);
				// The game's flat far pictures of shrubs the scene pass draws itself (engine `layer_fx/boards.rs`).
				let keep = g.keep_layers(field, v.eye, &w);
				if keep.contains(&false) && sprites.len() == w.len() && self.sources.len() == w.len() {
					let (mut a, mut b, mut c) = (keep.iter(), keep.iter(), keep.iter());
					w.retain(|_| a.next() == Some(&true));
					sprites.retain(|_| b.next() == Some(&true));
					self.sources.retain(|_| c.next() == Some(&true));
				}
				static LOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
				if !tris.is_empty() && *LOG.get_or_init(|| std::env::var_os("RAC3_LAYERS_LOG").is_some()) {
					eprintln!("orb_layers: {} captured, {} placed", tris.len(), w.len());
					if rac_engine::viewer::studio::active(g.level) && field%20==0 {
						for (t,sp) in w.iter().zip(&sprites).filter(|(t,_)|t.effect).take(9) {
							let mid=t.tex.rgba.get(t.tex.w*(t.tex.h/2)+t.tex.w/2);
							eprintln!("studio effect: {field} {:x} {}x{} add={} board={} rgba={:?} first={:?} mid={:?} uv={:?} xyz={:?}",
								t.id,t.tex.w,t.tex.h,t.additive,sp.is_some(),t.col[0],t.tex.rgba.first(),mid,t.uv,t.pos[0]);
						}
					}
				}
				drop(filtering);
				self.history.carriers.clone_from(&self.bodies.now);
				self.history.push(field, g.level as u32, w, sprites);
			}
			Update::Hold => {}
			Update::Clear => {
				self.sources.clear();
				g.set_layer_tris(&[]);
				self.history = History::default();
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn view() -> View {
		View {
			eye: [10.0, 20.0, 5.0],
			basis: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
			fx: 400.0,
			fy: 400.0,
			half: [256.0, 224.0],
		}
	}

	fn tri(p: LayerVert) -> LayerTri {
		let tex = std::sync::Arc::new(rac_formats::level::Texture {
			w: 1,
			h: 1,
			rgba: vec![[255; 4]],
		});
		LayerTri {
			v: [p; 3],
			tex,
			id: 1,
			additive: true,
			decal: false,
			world: None,
			depth: true,
			untextured: false,
			replace: false,
			zwrite: false,
			lash_source: None, slid: false, alpha: Default::default(),
		}
	}

	#[test]
	fn the_centre_pixel_is_straight_ahead_pulled_toward_the_eye() {
		let z = (16777216.0f32 / 320.0 - 480.0) as u32; // 10 m
		let p = LayerVert {
			px: 256.0 + 40.0,
			py: 224.0 + 40.0,
			z,
			rgba: [128; 4],
			uv: [0.0; 2],
			f: 255,
		};
		let w = projection(&view(), 480.).unproject(&p, &[]);
		let d = 10.0 / 1.002 - 0.15;
		assert!(
			(w[0] - (10.0 + d * 0.1)).abs() < 0.02 && (w[1] - (20.0 + d)).abs() < 0.05 && (w[2] - (5.0 - d * 0.1)).abs() < 0.02,
			"{w:?}"
		);
	}

	#[test]
	fn the_fog_factor_scales_the_colour_not_the_alpha() {
		let z = (16777216.0f32 / 320.0 - 480.0) as u32;
		let p = LayerVert {
			px: 256.0,
			py: 224.0,
			z,
			rgba: [128, 64, 128, 100],
			uv: [0.0; 2],
			f: 204,
		};
		let (w, _) = world(&[tri(p)], &view(), &[], 480.);
		assert_eq!(w.len(), 1);
		assert!((w[0].col[0][0] - 0.8).abs() < 1e-6 && (w[0].col[0][3] - 100.0 / 128.0).abs() < 1e-6);
	}

	#[test]
	fn effect_uses_the_world_record_even_with_no_screen_depth() {
		let mut t = tri(LayerVert {
			px: 1.0,
			py: 1.0,
			z: 0,
			rgba: [128; 4],
			uv: [0.0; 2],
			f: 255,
		});
		t.world = Some(
			[WVert {
				p: [0.0, 10.0, 0.0],
				off: [40.0, 0.0],
			}; 3],
		);
		let (w, sprites) = world(&[t], &view(), &[], 480.);
		let captured = w[0].pos;
		let mut h = History::default();
		assert!(sprites[0].is_some());
		h.push(1, 1, w, sprites);
		let w = h.at(Some(&view()), None);
		assert_eq!(w[0].pos, captured);
		assert!(w[0].effect);
		let [x, y, z] = w[0].pos[0];
		assert!((x - 10.9).abs() < 0.01 && (y - 29.005).abs() < 0.01 && z == 5.0);
	}

	#[test]
	fn a_triangle_without_a_depth_is_dropped() {
		let p = LayerVert {
			px: 256.0,
			py: 224.0,
			z: 0,
			rgba: [128; 4],
			uv: [0.0; 2],
			f: 255,
		};
		assert!(world(&[tri(p)], &view(), &[], 480.).0.is_empty());
	}
}
