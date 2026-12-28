//! [PC] Weapon effects (b126 B0): the kit a game pack drives with rows (`Pack::wfx_rows`, rows.rs). Per display frame `begin` reads the
//! level's rows (none = returns at once: nothing is taken, nothing drawn, no GPU object made), follows the effect-pool sprites the rows
//! name and the points the pack feeds (feed.rs), makes the looks' parts (parts.rs) on the sprites / points (Live), on the field they
//! appear (Birth) and on the field they are gone (Death, track.rs); `take` holds back the retail sprites of `hide` rows, `settle` gives
//! them back when the kit does not draw this pass, `draw` keeps the frame's cards under the budget (budget.rs) and draws them far to near
//! in the particle pass (gpu.rs, wfx.wgsl). `RAC_WFX=0` = off; the player's row is engine wfx_option.rs (the pack gives no rows while it is Original).

pub mod feed;
pub mod exposure;
pub mod reflection;
mod retail;
pub(in crate::viewer) mod rift_bend;
pub mod current;
pub mod look_coil;
pub mod look_rift; // g41
pub mod look_storm; // g42
pub mod look_shock_nitro; // g43
pub mod look_ry3no; // g44
mod look_disc; // g44
mod look_agents; // g44
pub mod look_lash;
pub mod look_trace;
pub mod look_detail;
pub mod look_discharge;
pub mod look_power;
pub mod look_barrier;
pub mod look_holo;
pub mod look_bouncer;
mod field_light;
pub mod look_arc; // [b133 WD] arcs + plasma bolts on the generated "arcs" layer
pub mod look_blast; // [b133 WA] bombs / rockets / mines / blasts (R&C2 explosives)
pub mod look_bolt; // [PC] b126 L2
pub mod look_energy; // [b133 WB] beam / arc / plasma orb / crackle / shock looks
pub mod look_meteor; // [b126 L1] the Meteor / Lava Gun look
pub mod look_signature; // [b139 WP] R68: strong signature layers
pub mod look_unit; // [b134 W3] units, decoys, blades, pulses, shield bubbles, muzzles, molten stream extras
pub mod look_wave; // [b133 WD2] shock rings, suction tube, twisted ray, swing ribbons on the generated "waves" layer
pub mod rows;
pub(crate) mod atlas;
pub(crate) mod budget;
pub(crate) mod book; // [b133 WA2] the explosion flipbooks (RG8 temperature / opacity)
pub(crate) mod lamp; // [b133 WL] point / segment lights, ranking
mod gpu;
pub(crate) mod parts;
pub(crate) mod track;

use super::firefx::{remove_quad, FireEnv, PartKey};
use super::firefx_gametime::GameClock;
use super::pipe_guard::{self, Effect};
use super::*;
use parts::{Card, Light};
use rows::{When, WfxRow};
use std::collections::BTreeMap;

/// The dev switch (`RAC_WFX=0` = off; the Options row "Weapon effects" works through the pack's rows, engine wfx_option.rs).
fn option() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC_WFX").map_or(true, |v| v.trim() != "0"))
}

/// The kit's state across frames.
#[derive(Default)]
pub struct WeaponFx {
	retail: retail::Retail,
	rift_bend: rift_bend::Bend,
	bouncer: look_bouncer::State,
	wake_field: Option<u32>,
	point_run: usize,
	last_lash: Option<f32>,
	barrier_hits: look_barrier::Impulses,
	/// The kit runs this frame (rows, the option, Particles Enhanced, not the Classic half, the shader not refused).
	on: bool,
	/// The kit draws this pass (`settle`).
	drawn: bool,
	rows: &'static [WfxRow],
	/// Per sprite of this frame's list: the row that took it.
	picks: Vec<Option<u16>>,
	/// The retail quads held back this frame, and those given back by the last `settle`.
	held: Vec<(PartKey, [Vertex; 4])>,
	given: Vec<(PartKey, [Vertex; 4])>,
	sprites: track::Tracker,
	points: track::Tracker,
	/// Cards made at a Birth / Death that live on (kit time), and this frame's one-frame cards.
	alive: Vec<Card>,
	frame: Vec<Card>,
	lash_mesh: Vec<Card>,
	lash_motion: look_lash::Motion,
	lights: Vec<Light>,
	/// [b133 WL] The camera of this frame (`begin`): the lights are ranked for it (`lights`).
	eye: [f32; 3],
	clock: GameClock,
	epoch: Option<f64>,
	level_seen: Option<usize>,
	field_epoch: Option<u32>,
	field_time: f32,
	field_obs: Vec<track::Obs>,
	feed_scratch: feed::Pair,
	pair_index: std::collections::HashMap<(u8, u32), usize>,
	light_budget: std::cell::Cell<Option<usize>>,
	/// Kit time (s since the epoch) and the particle quality (1..=3).
	t: f32,
	q: u8,
	obs: Vec<track::Obs>,
	events: Vec<track::Event>,
	pts: Vec<feed::WfxPoint>,
	/// [b137 G] [b139 LT] Every point key of the newest and the lost fields with the last field it lives in (sorted by key; the newest =
	/// `usize::MAX`), and the skip list cut from it per lost field: kept between frames.
	last_seen: Vec<(u64, usize)>,
	skip_buf: Vec<u64>,
	made: Vec<Card>,
	order: std::cell::RefCell<Vec<Card>>,
	fit_keep: std::cell::RefCell<Vec<bool>>,
	fit_scratch: std::cell::RefCell<Vec<(u32, f32, f32, u32)>>,
	/// [b134 F1] RV133 B n1: `with_lights`' working lists and its output, kept between redraws.
	light_out: std::cell::RefCell<(lamp::Scratch, Vec<lamp::KitLight>)>,
	res: std::cell::OnceCell<Option<gpu::Res>>,
	/// [b130 E] The warm-up draw was made (or the first real draw did it).
	warmed: std::cell::Cell<bool>,
	/// [b135 W1] This frame's cards are uploaded and the ground marks drawn (`draw_marks`): (marks, cards) for `draw`.
	prep: std::cell::Cell<Option<(u32, u32, u32)>>,
	/// [b135 W1] RV134 B n6: the frame's water / lava boxes (look_scorch.rs `set_water`), kept between frames.
	water_boxes: Vec<[f32; 5]>,
}

/// A point's tracker key: (tag, id).
fn point_key(tag: u8, id: u32) -> u64 {
	(tag as u64) << 32 | id as u64
}

fn seed_of(key: u64, frames: u32) -> u32 {
	(key as u32) ^ ((key >> 32) as u32).rotate_left(7) ^ frames.wrapping_mul(0x9e37_79b9)
}

fn retired_path(look: &rows::Look, normal: Option<[f32; 3]>) -> bool {
	look.parts.iter().any(|p| match p.kind {
		rows::Kind::Storm(look_storm::Phase::Flight | look_storm::Phase::Wake) => true,
		rows::Kind::Filaments { mode: current::Mode::Rift, .. } => normal.is_none_or(|v| v[2] == 0.),
		rows::Kind::Filaments { mode: current::Mode::Painted(_) | current::Mode::Knot
			| current::Mode::Nitro | current::Mode::NitroWake | current::Mode::Shock, .. } => true,
		_ => false,
	})
}

impl WeaponFx {
	fn off(&mut self) {
		self.bouncer.clear();
		self.last_lash = None;
		self.barrier_hits.reset(); self.wake_field = None;
		self.on = false;
		self.field_epoch = None;
		self.pts.clear();
		self.picks.clear();
		self.held.clear();
		self.given.clear();
		self.alive.clear();
		self.frame.clear();
		self.lash_mesh.clear();
		self.lights.clear();
		self.sprites.forget();
		self.points.forget();
		feed::set_wanted(false);
	}

	/// Start of a display frame (`set_particles`): `sprites` = this frame's sprite list (pool sprites carry `pool`), `fx` = the pool's
	/// per-sprite facts, `eye` = the camera.
	pub(in crate::viewer) fn begin(&mut self, level: usize, sprites: &[crate::prims::Sprite], fx: Option<&crate::fxpool::PoolFx<'_>>, eye: [f32; 3]) {
		self.light_budget.set(None);
		self.retail.begin();
		let rows = (crate::pack::get().wfx_rows)(level);
		if rows.is_empty() {
			if self.on {
				self.off();
			}
			return;
		}
		self.eye = eye;
		let g = crate::gfx::graphics();
		self.rows = rows;
		self.on = option() && g.particles && crate::splitview::fx(true) && !pipe_guard::off(Effect::Wfx);
		self.held.clear();
		self.given.clear();
		self.picks.clear();
		self.frame.clear();
		self.lash_mesh.clear();
		if !self.on {
			self.off();
			return;
		}
		feed::set_wanted(rows::has_points(rows));
		if feed::take_choice_change() { self.reset_instances(); }
		let displayed = feed::displayed_field();
		let counter = displayed.map(|d| d.0).or_else(|| fx.map(|f| f.frames));
		let jump = self.clock.update(super::firefx_clock::age(), counter, crate::field::field_dt() as f64);
		if self.level_seen.replace(level).is_some_and(|last| last != level) || jump {
			// A rewind can already have a valid new target queued by the worker.
			self.reset_instances();
			if displayed.is_none() { feed::clear(); }
		}
		let now = self.clock.shown(super::firefx_clock::age());
		let epoch = *self.epoch.get_or_insert(now);
		self.t = (now - epoch) as f32;
		self.field_time = self.t;
		if let Some((field, fraction)) = displayed {
			let origin = *self.field_epoch.get_or_insert(field);
			let dt = crate::field::field_dt();
			self.field_time = field.saturating_sub(origin) as f32 * dt;
			self.t = self.field_time + fraction * dt;
		}
		self.q = g.particles_q.clamp(1, 3);
		atlas::prewarm();
		self.lights.retain(|l| l.life > 0.0);
		if rows::has_sprites(rows) {
			self.classify_sprites(sprites, fx);
		}
		if rows::has_points(rows) {
			self.points_frame();
		}
		let t = self.t;
		self.alive.retain(|c| c.alive(t));
		let cap = 2 * budget::cards_cap(self.q);
		if self.alive.len() > cap {
			let over = self.alive.len() - cap;
			self.alive.drain(..over);
		}
		self.lights.retain(|l| l.fade(t) > 0.0);
	}

	/// The pool sprites the rows take (n-th pool sprite = the pool's n-th facts, as firefx `classify`), their Live parts and their
	/// Birth / Death parts.
	fn classify_sprites(&mut self, sprites: &[crate::prims::Sprite], fx: Option<&crate::fxpool::PoolFx<'_>>) {
		let Some(fx) = fx else {
			self.picks.resize(sprites.len(), None);
			return;
		};
		self.obs.clear();
		let mut n = 0usize;
		for sp in sprites {
			let pick = if sp.pool.is_some() {
				let at = n;
				n += 1;
				fx.sprite_types.get(at).and_then(|&ty| {
					let rgb = [sp.colour[0], sp.colour[1], sp.colour[2]];
					let r = rows::find_sprite(self.rows, ty, fx.sprite_texs.get(at).copied(), rgb)?;
					let key = fx.sprite_slots.get(at).copied().unwrap_or(at as u16) as u64;
					self.obs.push(track::Obs { key, row: r as u16, pos: sp.pos, rgb: sp.colour, to: None, normal: None });
					Some(r as u16)
				})
			} else {
				None
			};
			self.picks.push(pick);
		}
		let obs = std::mem::take(&mut self.obs);
		self.spawn(&obs, fx.frames, true);
		self.obs = obs;
	}

	/// The pack's points of this frame (blended between their last two fields) and their parts.
	fn points_frame(&mut self) {
		let pair = feed::snapshot(std::mem::take(&mut self.feed_scratch), self.level_seen.unwrap_or_default());
		let Some(frames) = pair.frames else {
			if pair.reset { self.reset_instances(); }
			self.bouncer.clear();
			self.feed_scratch = pair;
			self.pts.clear();
			return;
		};
		self.retail.view = feed::flash_view(frames);
		if pair.reset {
			self.points.forget();
			self.barrier_hits.reset();
			self.wake_field = None;
			self.last_lash = None;
			self.alive.clear();
			self.lights.clear();
		}
		let mut pts = std::mem::take(&mut self.pts);
		let mut obs = std::mem::take(&mut self.obs);
		pts.clear();
		let alpha = super::firefx_jet_lerp::alpha();
		pair.blend_with(alpha, &mut pts, &mut self.pair_index);
		feed::carry(&pair, alpha, &mut pts);
		self.bouncer.draw(&pair, &pts, alpha, self.eye, self.q);
		if pair.prev_frames.and_then(|n| n.checked_add(1)) == Some(frames) && !pair.reset && !pair.lash.is_empty() {
			look_lash::smooth(&pair.prev, &pair.cur, &mut pts, alpha);
		}
		// [b136 W4] The fields the render passed over since the last frame, oldest first, undrawn blended: their one-field points live.
		// [b137 G] RV136 M1: a lost field feeds the tracker (Birth / Death) but makes Live parts (one-frame cards and lights) only for
		// the points the newest field no longer has (a drip, a splash, a muzzle flash): a point living on is drawn once, by the newest.
		// [b139 LT] RV138 n3: one sorted list of (key, last field it lives in) built once; each lost field's skip list is a filtered copy
		// of it (already sorted): no clone + sort per lost field. The newest field counts as the last one.
		let mut last = std::mem::take(&mut self.last_seen);
		let mut skip = std::mem::take(&mut self.skip_buf);
		last.clear();
		if !pair.lost.is_empty() {
			last.extend(pts.iter().map(|p| (point_key(p.tag, p.id), usize::MAX)));
			for (i, (_, points)) in pair.lost.iter().enumerate() {
				last.extend(points.iter().map(|p| (point_key(p.tag, p.id), i)));
			}
			last.sort_unstable();
			last.dedup_by(|b, a| a.0 == b.0 && { a.1 = a.1.max(b.1); true });
		}
		// [b138 LG] RV137 n6: a point alive in several lost fields makes its Live parts in the last of them only.
		for (i, (lost, points)) in pair.lost.iter().enumerate() {
			self.point_obs(points, &mut obs);
			skip.clear();
			skip.extend(last.iter().filter(|k| k.1 > i).map(|k| k.0));
			let born = self.field_time - frames.saturating_sub(*lost) as f32 * crate::field::field_dt();
			self.spawn_sample(&obs, &obs, *lost, false, &skip, born);
		}
		self.last_seen = last;
		self.skip_buf = skip;
		self.point_obs(&pts, &mut obs);
		if alpha < 1. && !pair.prev.is_empty() {
			let mut raw = std::mem::take(&mut self.field_obs);
			self.point_obs(&pair.cur, &mut raw);
			self.spawn_sample(&obs, &raw, frames, false, &[], self.field_time);
			self.field_obs = raw;
		} else {
			self.spawn(&obs, frames, false);
		}
		let live = look_lash::path(&pts);
		self.retail.lash = live.and_then(|_| look_lash::path(&pair.cur));
		if live.is_some() || !pair.lash.is_empty() {
			// A surviving swing may have no camera or the next weapon's view.
			// Only a view carrying the lash anchors owns its upgrade selector.
			let selector = match self.retail.view {
				// Retail strip identification always uses the true selector.
				// The pack's optional dye applies only to the replacement.
				Some(v) if v.lash_edges.is_some() && v.selector >= 2 => v.selector,
				_ => match pts.iter().find(|p| p.tag == look_lash::TAG).and_then(|p| p.rgb) {
					Some(rgb) if rgb == look_lash::early_glow() => 0,
					_ => 2,
				},
			};
			self.lash_motion.draw(live, self.retail.lash, &pair.lash, alpha, frames, selector, &mut self.lash_mesh);
			if crate::devtune::f32("wfx_dump_lamps", 0.) > 0. {
				eprintln!("[wfx lash display] field {frames} prev {:?} alpha {alpha} eye {:?} links {live:?}", pair.prev_frames, self.eye);
			}
		}
		self.obs = obs;
		self.pts = pts;
		self.feed_scratch = pair;
	}

	/// The tracker observations of the pack's points (those no row follows are dropped).
	fn point_obs(&self, pts: &[feed::WfxPoint], obs: &mut Vec<track::Obs>) {
		obs.clear();
		let mut by_tag = [None; 256];
		for (r, row) in self.rows.iter().enumerate() {
			if let rows::Src::Point(tag) = row.src { by_tag[tag as usize].get_or_insert(r); }
		}
		for p in pts {
			if look_bouncer::active(p.tag) { continue; } // g48 owns this history
			let Some(r) = by_tag[p.tag as usize] else { continue };
			let rgb = p.rgb.unwrap_or([1.0; 3]);
			let normal = if exposure::emitter(p.tag) == exposure::Emitter::Salvo {
				// Distance to the closest other head in the plane normal
				// to this sight line. Never move a PAL actor to fake a gap.
				let ray: [f32; 3] = std::array::from_fn(|i| p.pos[i] - self.eye[i]);
				let d = ray.iter().map(|x| x * x).sum::<f32>().max(0.001);
				let gap = pts.iter().filter(|q| q.tag == p.tag && q.id != p.id).map(|q| {
					let v: [f32; 3] = std::array::from_fn(|i| q.pos[i] - self.eye[i]);
					let depth = (0..3).map(|i| v[i] * ray[i]).sum::<f32>().max(0.001);
					(0..3).map(|i| (v[i] * d / depth - ray[i]).powi(2)).sum::<f32>()
				}).fold(1., f32::min).sqrt();
				if look_ry3no::active(p.tag) { p.normal.map(|n| [n[0], gap, 0.]) } else { Some([gap, 0., 0.]) } // g44
			} else { p.normal };
			obs.push(track::Obs { key: point_key(p.tag, p.id), row: r as u16, pos: p.pos, rgb: [rgb[0], rgb[1], rgb[2], 1.0], to: p.to, normal });
		}
	}

	/// Live parts on `obs`, then the field's Birth / Death parts (`sprite` = the sprite tracker, else the points').
	fn spawn(&mut self, obs: &[track::Obs], frames: u32, sprite: bool) {
		self.spawn_skip(obs, frames, sprite, &[]);
	}

	/// `spawn`, with no Live parts for the keys in `skip` (sorted): [b137 G] a lost field's points the newest field draws.
	fn spawn_skip(&mut self, obs: &[track::Obs], frames: u32, sprite: bool, skip: &[u64]) {
		self.spawn_sample(obs, obs, frames, sprite, skip, if sprite { self.t } else { self.field_time });
	}

	// Only live geometry follows the displayed blend. Persistent effects use field endpoints.
	fn spawn_sample(&mut self, obs: &[track::Obs], raw: &[track::Obs], frames: u32, sprite: bool, skip: &[u64], born: f32) {
		let (t, q) = (self.t, self.q);
		let mut made = std::mem::take(&mut self.made);
		made.clear();
		if !sprite {
			self.barrier_hits.sample(self.rows, raw, frames, born, q, &mut made, &mut self.lights);
		}
		let previous = self.wake_field;
		let fresh = !sprite && self.wake_field.replace(frames) != Some(frames);
		if fresh {
			self.point_run = if previous.and_then(|k| k.checked_add(1)) == Some(frames) {
				(self.point_run + 1).min(track::HIST - 1)
			} else { 0 };
		}
		let swinging = !sprite && obs.iter().any(|o| exposure::source_kind(o.key) == exposure::Emitter::Lash);
		if swinging { self.last_lash = Some(born); }
		// The returning hand can stop producing links before its afterglow
		// clears. Ease the grid back in kit time, including on redraws.
		let veil = self.last_lash.map_or(0., |last| {
			let age = (t - last) / look_power::tune("wfx_lash_release_s", 0.20).max(0.001);
			((1. - age) * 2.).clamp(0., 1.)
		});
		let volley = !sprite && obs.iter().any(|o| exposure::source_kind(o.key) == exposure::Emitter::Salvo);
		let wearer = if !sprite && veil > 0. {
			obs.iter().find(|o| self.rows[o.row as usize].look.parts.iter()
				.any(|p| matches!(p.kind, rows::Kind::Cells { flat: false })))
				.map(|o| super::shield_track::displayed_bubble().unwrap_or((o.pos, 0.95)))
		} else { None };
		if !sprite { self.retail.wearer = wearer.map(|(c, r)| (c, r, veil)); }
		for (o, field) in obs.iter().zip(raw) {
			let tracker = if sprite { &self.sprites } else { &self.points };
			let seen = tracker.get(o.key);
			// A retired path must not be redrawn over its hit during catch-up.
			let recovering = !sprite && born < self.field_time;
			let show = skip.binary_search(&o.key).is_err() && !(recovering && (seen.is_some()
				|| retired_path(self.rows[o.row as usize].look, o.normal)));
			let at = parts::At { pos: o.pos, vel: seen.map_or([0.0; 3], |s| s.vel), to: o.to, normal: o.normal, rgb: o.rgb, hist: seen.map_or(&[][..], |s| {
				let h = s.hist();
				if sprite { return h; }
					let prior = if fresh { h } else { h.get(1..).unwrap_or_default() };
					&prior[..prior.len().min(self.point_run)]
			}) };
			let path = if sprite { None } else { feed::ry3no_path::sample(o.key, field.pos, at.hist) }; // g44
			let at = parts::At { hist: path.as_ref().map_or(at.hist, |v| v.points()), ..at }; // g44
			let (first, lamp) = (made.len(), self.lights.len());
			if fresh && field.to.is_some() {
				let source = parts::At { pos: field.pos, to: field.to, normal: field.normal, ..at };
				look_power::linger(self.rows[o.row as usize].look, &source, born, seed_of(o.key, frames), q, &mut made, &mut self.lights);
			}
			for part in self.rows[o.row as usize].look.parts.iter().filter(|p| show && p.when == When::Live) {
				let start = made.len();
				let stable = matches!(part.kind, rows::Kind::Filaments { .. } | rows::Kind::Detail(_))
					&& !matches!(part.kind, rows::Kind::Detail(look_detail::Detail::Hydra));
				let seed = seed_of(o.key, if stable { 0 } else { frames });
				parts::emit(part, &at, t, q, seed, &mut made, &mut self.lights);
				if wearer.is_some() && matches!(part.kind, rows::Kind::Cells { flat: false }) {
					// Keep the outer contour, subdue the grid, wandering strands
					// and sparkles while the lash crosses the wearer.
					let share = 1. - veil * (1. - look_power::tune("wfx_lash_shell", 0.23).min(1.));
					for c in &mut made[start..] {
						c.c0[3] *= share;
						// Shell c1.w carries impact time, not opacity.
						if c.kind() != 8 { c.c1[3] *= share; }
					}
				}
				if matches!(part.kind, rows::Kind::Cells { .. }) {
					self.barrier_hits.impacts(o.key, start, &mut made);
				}
			}
			if volley { exposure::crossing(self.eye, o, obs, &mut made[first..]); }
			if let Some((centre, r)) = wearer.filter(|_| exposure::source_kind(o.key) == exposure::Emitter::Lash) {
				look_lash::protect(self.eye, centre, r, &at, &mut made[first..]);
			}
			if !sprite { exposure::source(o.key, o.normal, &mut made[first..], &mut self.lights[lamp..]); }
		}
		let mut events = std::mem::take(&mut self.events);
		events.clear();
		let tracker = if sprite { &mut self.sprites } else { &mut self.points };
		tracker.field(frames, raw, crate::field::field_dt(), &mut events);
		for ev in &events {
			let (when, s) = match ev {
				track::Event::Birth(s) => (When::Birth, s),
				track::Event::Death(s) => (When::Death, s),
			};
			let Some(row) = self.rows.get(s.last.row as usize) else { continue };
			let o = &s.last;
			let at = parts::At { pos: o.pos, vel: s.vel, to: o.to, normal: o.normal, rgb: o.rgb, hist: s.hist() };
			let (first, lamp) = (made.len(), self.lights.len());
			for part in row.look.parts.iter().filter(|p| p.when == when) {
				parts::emit(part, &at, born, q, seed_of(o.key, frames), &mut made, &mut self.lights);
			}
			if volley { exposure::crossing(self.eye, o, obs, &mut made[first..]); }
			if let Some((centre, r)) = wearer.filter(|_| exposure::source_kind(o.key) == exposure::Emitter::Lash) {
				look_lash::protect(self.eye, centre, r, &at, &mut made[first..]);
			}
			if !sprite { exposure::source(o.key, o.normal, &mut made[first..], &mut self.lights[lamp..]); }
		}
		self.events = events;
		for c in made.drain(..) {
			if c.life() > 0.0 {
				self.alive.push(c);
			} else {
				self.frame.push(c);
			}
		}
		self.made = made;
	}

	/// A retail pool sprite quad of sprite `si`: held back (true) when its row hides the retail sprite.
	pub(in crate::viewer) fn take(&mut self, si: usize, retail: (PartKey, [Vertex; 4])) -> bool {
		if !self.on {
			return false;
		}
		let Some(Some(r)) = self.picks.get(si).copied() else { return false };
		if !self.rows.get(r as usize).is_some_and(|row| row.hide) {
			return false;
		}
		self.held.push(retail);
		true
	}

	/// Layer geometry replaced by fed points gets the same per-pass fallback as
	/// pool sprites. Called after begin and before the first settle of the redraw.
	pub(in crate::viewer) fn hold_layer(&mut self, key: PartKey, vertices: [Vertex; 4]) {
		self.held.push((key, vertices));
	}

	/// Before a pass that draws particles (as firefx `settle`): what the last pass gave back goes out again; when the kit does not draw
	/// this pass (`want` false, off, refused), the held retail quads go back into `verts`.
	pub(in crate::viewer) fn settle(&mut self, verts: &mut BTreeMap<PartKey, Vec<Vertex>>, want: bool) {
		self.retail.restore(verts);
		*self.prep.get_mut() = None; // [b135 W1] no mark range carries over to a frame whose particle pass did not draw them
		for (key, quad) in self.given.drain(..) {
			if let Some(v) = verts.get_mut(&key) {
				remove_quad(v, &quad);
				if v.is_empty() {
					verts.remove(&key);
				}
			}
		}
		// [b131 E2 m1] Hold the retail quads back only when the kit can really draw (as `draw`): while the atlas worker runs the shot
		// keeps its retail sprites. `ready()` counts asks, so a worker that never ran gives way after 300 passes (one ask per pass; `draw` does not ask again).
		self.drawn = crate::splitview::fx(self.on && want) && !pipe_guard::off(Effect::Wfx) && (self.res.get().is_some() || (atlas::ready() && gpu::lash_ready()));
		if self.drawn {
			self.retail.limit(verts, self.eye, &self.pts, &self.bouncer);
			return;
		}
		for (key, quad) in &self.held {
			verts.entry(*key).or_default().extend(*quad);
		}
		self.given = self.held.clone();
	}

	// Settlement can hide the retail lash before the first live pipeline request fails.
	pub(in crate::viewer) fn restore_if_refused(&mut self, env: &FireEnv<'_>, verts: &mut BTreeMap<PartKey, Vec<Vertex>>) {
		if self.drawn && self.res_for(env).is_none() {
			self.settle(verts, false);
		}
	}

	/// [b135 W1] RV134 B M1: first thing of the particle pass (groups 0 and 2 bound by the caller, before the retail pool runs and the
	/// fire): the ground marks. They darken only the opaque scene under them; the retail fire / sparks / muzzle flashes, firefx flames
	/// and the kit's own cards then blend over a mark as over any ground (drawn after it they were darkened ~90 % for up to 8 s).
	pub(in crate::viewer) fn draw_marks(&self, pass: &mut wgpu::RenderPass<'_>, env: &FireEnv<'_>, cam: &Camera, size: (u32, u32), scene: (&wgpu::Buffer, &wgpu::TextureView), restore: &wgpu::BindGroup) {
		self.prep.set(None);
		let Some(res) = self.res_for(env) else { return };
		if self.frame.is_empty() && self.alive.is_empty() && self.lash_mesh.is_empty() && self.bouncer.cards.is_empty() && self.warmed.get() { return; }
		res.set_scene(pass, env.device, scene);
		let Some((m, n, end)) = self.prepare(res, pass, env, cam, size) else {
			pass.set_bind_group(0, restore, &[]);
			return;
		};
		res.draw_range(pass, true, 0..m);
		self.prep.set(Some((m, n, end)));
		pass.set_bind_group(0, restore, &[]);
	}

	/// [P88 MEMORY] The level is left.
	pub(in crate::viewer) fn forget_scene(&self) {
		if let Some(r) = self.res.get().and_then(|r| r.as_ref()) { r.forget_scene(); }
	}

	/// Inside the particle pass (groups 0 and 2 bound by the caller): this frame's cards, under the budget, far to near. [b135 W1] The
	/// ground marks went first (`draw_marks`); without that call (no caller made it this frame) they draw here, first.
	pub(in crate::viewer) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, env: &FireEnv<'_>, cam: &Camera, size: (u32, u32), scene: (&wgpu::Buffer, &wgpu::TextureView), restore: &wgpu::BindGroup,
		lens_size: Option<wgpu::Extent3d>) -> Vec<rift_bend::Region> {
		let Some(res) = self.res_for(env) else { return Vec::new() };
		if self.frame.is_empty() && self.alive.is_empty() && self.lash_mesh.is_empty() && self.bouncer.cards.is_empty() && self.warmed.get() { return Vec::new(); }
		res.set_scene(pass, env.device, scene);
		let (m, n, end) = match self.prep.take() {
			Some(p) => p,
			None => {
				let Some((m, n, end)) = self.prepare(res, pass, env, cam, size) else {
					pass.set_bind_group(0, restore, &[]);
					return Vec::new();
				};
				res.draw_range(pass, true, 0..m);
				(m, n, end)
			}
		};
		let lenses = rift_bend::submit(res, pass, &self.order.borrow(), m..n, &env.view_proj, lens_size);
		res.draw_lash(pass, n..end);
		pass.set_bind_group(0, restore, &[]);
		lenses
	}

	/// The GPU side when the kit draws this pass (made at the first such frame, inside the build guard).
	fn res_for(&self, env: &FireEnv<'_>) -> Option<&gpu::Res> {
		if !self.drawn || env.partfx.soft_bind().is_none() {
			return None;
		}
		// [b128 K] Warm-up (RV127 C m1): the pipeline and the atlas are made on the first frame the kit draws, not mid-game at the
		// first shot (as firefx makes its pipelines at its first on-frame).
		// [b130 E] The atlas chains come from a worker started at the first `begin`: until it is done nothing is made (the render thread
		// would wait for it inside `Res::new`); the kit draws from the first frame after.
		// [b132 D] No `atlas::ready()` here: `drawn` is only set by `settle`, which asked once this pass (asks are counted).
		self.res.get_or_init(|| pipe_guard::guard(env.device, Effect::Wfx, || gpu::Res::new(env))).as_ref()
	}

	/// This frame's cards under the budget, far to near with the ground marks first, uploaded once: (marks, cards).
	/// No card: the warm-up draw once, None.
	fn prepare(&self, res: &gpu::Res, pass: &mut wgpu::RenderPass<'_>, env: &FireEnv<'_>, cam: &Camera, (width, height): (u32, u32)) -> Option<(u32, u32, u32)> {
		if self.alive.is_empty() && self.frame.is_empty() && self.lash_mesh.is_empty() && self.bouncer.cards.is_empty() {
			if !self.warmed.replace(true) {
				res.warm(pass, env, cam, self.t);
			}
			return None;
		}
		self.warmed.set(true);
		let mut order = self.order.borrow_mut();
		order.clear();
		order.extend_from_slice(&self.alive);
		order.extend_from_slice(&self.frame);
		if let Some((centre, r, veil)) = self.retail.wearer {
			look_lash::clear_afterglow(&mut order, cam.pos, centre, r, veil, self.t);
		}
		exposure::screen(&mut order, cam, self.t, width as f32 / height.max(1) as f32);
		let px_per_m = height as f32 / (2.0 * cam.tan_half.max(1e-3));
		let mut scratch = self.fit_scratch.borrow_mut();
		budget::fit_reusing(&mut order, &mut scratch, cam.pos, self.t, px_per_m, width as f32 * height as f32, self.q, &mut self.fit_keep.borrow_mut());
		let forward = [cam.pitch.cos() * cam.yaw.cos(), cam.pitch.cos() * cam.yaw.sin(), cam.pitch.sin()];
		// Independent, bounded mesh. Never thin individual heads or break a path at the particle cap.
		order.extend_from_slice(&self.bouncer.cards);
		let m = budget::sort_far_to_near(&mut order, cam.pos, forward, self.t, &mut scratch);
		// Never cull individual spans of the connected mesh in the sprite budget.
		let n = order.len() as u32;
		self.lash_motion.prepare(&self.lash_mesh, cam, self.retail.phase, &mut order);
		let end = res.upload(env, cam, self.t, &order);
		Some((m.min(end), n.min(end), end))
	}

	/// [b139 LT] `reserve` = slots of the Particles quality's light count the caller fills first (the shield's lights): the kit's split
	/// (lamp.rs `split_budget`) is made on what is left, so chaining them first never cuts it.
	/// `f` of the kit's lights of this frame: place, colour x fade, reach, half segment (lamp.rs `KitLight`), the strongest for the eye
	/// first; none when `on` is false (the warp, Particles off) or the kit is off. [b134 F1] RV133 B n1: kept lists, no Vec per redraw.
	pub(in crate::viewer) fn with_lights<R>(&self, on: bool, reserve: usize, f: impl FnOnce(&[lamp::KitLight]) -> R) -> R {
		if !crate::splitview::fx(on && self.on) {
			return f(&[]);
		}
		let mut held = self.light_out.borrow_mut();
		let (scratch, out) = &mut *held;
		// [b128 K] RV127 C n3: no more than the Particles quality's light count (Low 2, Medium 4). [b133 WL] The strongest for the eye
		// (brightness x screen nearness, lamp.rs `rank`), no longer the first made.
		let budget = super::partfx::light_count(self.q).saturating_sub(reserve);
		// Budget the displayed lash as a group. Ranking its individual
		// chords by eye distance would leave holes on the far side.
		let lash = if self.lash_mesh.is_empty() { 0 } else { budget.min(look_lash::LIGHT_CAP) };
		if self.light_budget.get() != Some(budget) {
			lamp::strongest_into(&self.lights, self.t, self.eye, budget - lash, scratch, out);
			look_lash::lights(&self.lash_mesh, lash, out);
			out.extend_from_slice(&self.bouncer.lamps); // Winner accepts 64, legacy passes take their prefix.
			self.light_budget.set(Some(budget));
		}
		if crate::devtune::f32("wfx_dump_lamps", 0.) > 0. && !out.is_empty() {
			eprintln!("[wfx lamps] t={:.3} candidates={} selected={} {:?}", self.t, self.lights.len(), out.len(), out);
		}
		f(&out[..])
	}

	/// A swapped world (respawn, savestate, level): nothing carries over.
	pub(in crate::viewer) fn forget(&mut self) {
		self.reset_instances();
		feed::clear();
	}

	fn reset_instances(&mut self) {
		self.bouncer.clear();
		self.light_budget.set(None);
		self.pts.clear();
		self.last_lash = None;
		self.barrier_hits.reset(); self.wake_field = None;
		self.sprites.forget();
		self.points.forget();
		self.alive.clear();
		self.frame.clear();
		self.lash_mesh.clear();
		self.lights.clear();
		self.epoch = None;
		self.field_epoch = None;
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// [b135 W1] RV134 B M1: the ground marks go to the front (their own draw before the retail particle runs), the other cards keep
	/// their far-to-near order.
	#[test]
	fn marks_go_first_and_the_rest_keeps_its_order() {
		let card = |x: f32, g: f32| Card { p0: [x, 0.0, 0.0, 0.0], g: [0.0, 0.0, g, 4.0], ..Default::default() };
		let mut cards = vec![card(9.0, 0.5), card(8.0, -1.0), card(7.0, 0.0), card(6.0, 1.0), card(5.0, -1.0)];
		let marks_first = |cards: &mut [Card]| budget::sort_far_to_near(cards, [0.; 3], [1., 0., 0.], 0., &mut Vec::new());
		assert_eq!(marks_first(&mut cards), 2);
		let xs: Vec<f32> = cards.iter().map(|c| c.p0[0]).collect();
		assert_eq!(xs, vec![8.0, 5.0, 9.0, 7.0, 6.0]);
		let mut none = vec![card(1.0, 0.0)];
		assert_eq!(marks_first(&mut none), 0);
	}

	fn v(x: f32) -> Vertex {
		Vertex { pos: [x, 0.0, 0.0], uv: [0.0; 2], normal: [0.0; 3], colour: [1.0; 4], light: [0.0; 4] }
	}

	fn retail(x: f32) -> (PartKey, [Vertex; 4]) {
		((1, true, 7), [v(x), v(x + 1.0), v(x + 2.0), v(x + 3.0)])
	}

	/// No rows (both games today): begin leaves the kit off, nothing is taken, and settle changes nothing.
	#[test]
	fn no_rows_takes_nothing() {
		let mut w = WeaponFx::default();
		let sprites = vec![crate::prims::Sprite { pos: [0.0; 3], size: 1.0, rot: 0.0, colour: [1.0; 4], tex: 0, additive: true, pool: Some(0), flat: false }];
		w.begin(0, &sprites, None, [0.0; 3]);
		assert!(!w.on);
		assert!(!w.take(0, retail(0.0)));
		let mut verts: BTreeMap<PartKey, Vec<Vertex>> = BTreeMap::new();
		w.settle(&mut verts, true);
		assert!(verts.is_empty() && !w.drawn);
		assert_eq!(w.with_lights(true, 0, |l| l.len()), 0);
	}

	/// Held quads go back when the kit does not draw this pass, and the next pass takes them out again first.
	#[test]
	fn settle_gives_held_quads_back_when_not_drawn() {
		let mut w = WeaponFx::default();
		w.held.push(retail(0.0));
		let mut verts: BTreeMap<PartKey, Vec<Vertex>> = BTreeMap::new();
		w.settle(&mut verts, false);
		assert_eq!(verts.get(&(1, true, 7)).map(|v| v.len()), Some(4));
		w.settle(&mut verts, false);
		assert_eq!(verts.get(&(1, true, 7)).map(|v| v.len()), Some(4), "given back once, not twice");
		w.on = true;
		gpu::wait_lash_art();
		let _ = atlas::chain(); // the atlas is made: the kit can draw
		w.settle(&mut verts, true);
		assert!(w.drawn && verts.is_empty(), "a drawing pass takes them out again");
	}

	/// Particle setup precedes both split passes. Even if a caller requests the
	/// effect, Classic needs the source geometry and must leave the next pass intact.
	#[test]
	fn split_classic_restores_layer_even_when_effect_is_requested() {
		let mut w = WeaponFx { on: true, ..Default::default() };
		let (key, vertices) = retail(0.0);
		w.hold_layer(key, vertices);
		gpu::wait_lash_art();
		let _ = atlas::chain();
		let mut verts = BTreeMap::new();
		crate::splitview::set_classic(true);
		w.settle(&mut verts, true);
		crate::splitview::set_classic(false);
		assert!(!w.drawn);
		assert_eq!(verts.get(&key).map(Vec::len), Some(4));
		w.settle(&mut verts, true);
		assert!(w.drawn && verts.is_empty());
	}

	/// [b131 E2 m1] While the atlas is not made (and the kit has no resources) the held retail quads stay in the retail pass.
	#[test]
	fn settle_keeps_retail_quads_while_the_atlas_is_not_ready() {
		if atlas::built() {
			return; // another test made it first: the not-ready window no longer exists in this process
		}
		let mut w = WeaponFx { on: true, ..Default::default() };
		w.held.push(retail(0.0));
		let mut verts: BTreeMap<PartKey, Vec<Vertex>> = BTreeMap::new();
		w.settle(&mut verts, true);
		if !atlas::built() { // (another test may have made it meanwhile)
			assert!(!w.drawn && verts.get(&(1, true, 7)).map(|v| v.len()) == Some(4));
		}
	}

	/// [b137 G] RV136 M1: a lost field makes Live parts only for the points the newest field no longer has; a point living on gets
	/// its one-frame light once per frame (by the newest field), not once per lost field too.
	#[test]
	fn lost_fields_draw_only_their_one_field_points() {
		use rows::{Cell, Class, Kind, Part};
		static PARTS: [Part; 1] = [Part { when: When::Live, kind: Kind::Light { reach: 4.0, gain: 1.0 }, class: Class::Flash, cell: Cell { layer: 0, first: 0, frames: 1, grid: 1 }, colour: [[1.0; 4]; 2], tinted: false, size: [0.0; 2], life: 0.0, additive: true, glow: 0.0 }];
		static LOOK: rows::Look = rows::Look { name: "lit", parts: &PARTS };
		static ROWS: [WfxRow; 1] = [WfxRow { src: rows::Src::Point(7), look: &LOOK, hide: false }];
		let mut w = WeaponFx { on: true, rows: &ROWS, ..Default::default() };
		let pt = |id: u32, x: f32| feed::WfxPoint { tag: 7, id, pos: [x, 0.0, 0.0], to: None, rgb: None, normal: None };
		let mut obs = Vec::new();
		// Field 11 was passed over: point 1 lives on into field 12, point 2 (a muzzle flash) was there in field 11 only.
		let newest = vec![point_key(7, 1)];
		w.point_obs(&[pt(1, 0.0), pt(2, 5.0)], &mut obs);
		w.spawn_skip(&obs, 11, false, &newest);
		assert_eq!(w.lights.len(), 1, "only the one-field point of the lost field");
		assert_eq!(w.lights[0].pos, [5.0, 0.0, 0.0]);
		w.point_obs(&[pt(1, 1.0)], &mut obs);
		w.spawn(&obs, 12, false);
		assert_eq!(w.lights.len(), 2, "the living point once, at the newest place");
		assert_eq!(w.lights.iter().filter(|l| l.pos[0] < 2.0).count(), 1);
		assert!(w.points.get(point_key(7, 1)).is_some(), "the tracker follows the skipped point too");
	}

	/// A hide row takes its picked sprite while on; a row that draws on top does not.
	#[test]
	fn take_follows_the_rows_hide() {
		static LOOK: rows::Look = rows::Look { name: "t", parts: &[] };
		static ROWS: [WfxRow; 2] = [
			WfxRow { src: rows::Src::Sprite { ty: 1, tex: None, hue: rows::Hue::Any }, look: &LOOK, hide: true },
			WfxRow { src: rows::Src::Sprite { ty: 2, tex: None, hue: rows::Hue::Any }, look: &LOOK, hide: false },
		];
		let mut w = WeaponFx { on: true, rows: &ROWS, picks: vec![Some(0), Some(1), None], ..Default::default() };
		assert!(w.take(0, retail(0.0)));
		assert!(!w.take(1, retail(1.0)));
		assert!(!w.take(2, retail(2.0)));
		assert_eq!(w.held.len(), 1);
	}
}

impl WeaponFx {
    pub(super) fn boot(&self,env:&crate::viewer::firefx::FireEnv<'_>) {
        self.res.get_or_init(||pipe_guard::guard(env.device,Effect::Wfx,||gpu::Res::new(env)));
    }
}
