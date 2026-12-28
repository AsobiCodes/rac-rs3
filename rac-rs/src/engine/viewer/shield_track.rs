//! Fit and track a rotating shield in world geometry from the water program.
//! Only a small closed sphere around the hero qualifies. A failed fit leaves
//! every batch with the regular renderer. Hits follow movers at the shell.
mod display;
use crate::gsfull::water::WaterBatch;
use crate::viewer::shieldfx::{self, Shield, HITS};
use std::sync::Mutex;
use std::time::Instant;

/// A bubble's sphere radius (m) must lie in this range.
const R_RANGE: [f32; 2] = [0.4, 3.0];
/// The vertices' spread off the fitted sphere (RMS, x the radius) must stay under this.
const FIT_RMS: f32 = 0.12;
/// The shape must be at least this tall (z extent, x the radius): a closed bubble, not a curved piece of water.
const TALL: f32 = 1.2;
/// Vertices of one texture needed to try a fit, and at most (a bubble is a few hundred).
const VERTS: [usize; 2] = [24, 4000];
/// Seconds the drop dissolves over, and the gap after which a bubble seen again is a new raise.
const DROP_S: f32 = 0.5;
const NEW_GAP_S: f32 = 0.3;
/// [b137 S2] A clock step back larger than this (s) is a jump (a savestate load), smaller ones are float rounding.
const BACK_S: f32 = 0.5;

/// [b137 S2] The field clock's next value: never back by less than BACK_S. Cause of build 137 S's "dome vanishes on hits": a redraw
/// later than one field after its field capped the clock at `field x dt + dt`, and the next field's `(field + 1) x dt` came out one
/// float step SMALLER (8.0200005 then 8.0199995 at field 401), so `see` took the bubble as a new raise every field or two (the cells
/// off above the raise band, the hits cleared): slow redraws = explosions = exactly the hit fields.
fn next_clock(old: f32, c: f32) -> f32 {
	if c < old && c > old - BACK_S { old } else { c }
}
/// Seconds a hit ripples.
const HIT_S: f32 = 1.0; // [b139 SR] was 0.7: the engine's wave takes a second to run over the shell
/// A moby that vanishes between these distances from the centre (x the radius), after flying at it this fast (m per field), hit it.
/// [b138 SC] A-m3: pickups (bolts) fly into Ratchet's body and vanish well inside the dome, so the shell band starts near the dome
/// itself, and the mover must fly AT the centre (cosine of its step with the way to the centre at least HIT_AIM).
const HIT_SHELL: [f32; 2] = [0.85, 1.6];
const HIT_SPEED: f32 = 0.08;
const HIT_AIM: f32 = 0.7;
/// [b139 SR] R77: no retail hit state was found in RAM (our notes), so a mover that touches the shell also rings it: it is at
/// this distance band from the centre (x the radius), not flying away, and the same record rings at most every TOUCH_GAP_S (a melee
/// enemy pressing on the dome, a sprite-like shot grazing it).
const TOUCH_SHELL: [f32; 2] = [0.95, 1.4];
const TOUCH_GAP_S: f32 = 0.45;
/// [b138 SC] A-m2: the bubble belongs to Ratchet: its centre lies within this (m, horizontal) of the hero and within its radius + HERO_DZ
/// vertically (as ground_src.rs `bubble_r`). A bubble elsewhere is not the Shield Charger.
const HERO_NEAR: f32 = 1.5;
const HERO_DZ: f32 = 0.5;
/// A centre this many radii from the last one is another bubble (a new raise).
const JUMP_R: f32 = 2.0;

fn near_hero(c: [f32; 3], r: f32, hero: [f32; 3]) -> bool {
	(c[0] - hero[0]).hypot(c[1] - hero[1]) <= HERO_NEAR && (c[2] - hero[2]).abs() <= r + HERO_DZ
}

/// A least-squares sphere through `pts`: (centre, radius, RMS of the distance off it). None: too few points or a flat set.
pub fn fit_sphere(pts: &[[f32; 3]]) -> Option<([f32; 3], f32, f32)> {
	if pts.len() < 4 {
		return None;
	}
	// |p|^2 = 2 c.p + k  (k = r^2 - |c|^2): normal equations in (cx, cy, cz, k), in f64 about the mean (well conditioned far from 0).
	let n = pts.len() as f64;
	let m: [f64; 3] = std::array::from_fn(|k| pts.iter().map(|p| p[k] as f64).sum::<f64>() / n);
	let mut a = [[0.0f64; 5]; 4];
	for p in pts {
		let q = [p[0] as f64 - m[0], p[1] as f64 - m[1], p[2] as f64 - m[2]];
		let row = [2.0 * q[0], 2.0 * q[1], 2.0 * q[2], 1.0];
		let b = q[0] * q[0] + q[1] * q[1] + q[2] * q[2];
		for i in 0..4 {
			for j in 0..4 {
				a[i][j] += row[i] * row[j];
			}
			a[i][4] += row[i] * b;
		}
	}
	let x = solve4(a)?;
	let c = [x[0] + m[0], x[1] + m[1], x[2] + m[2]];
	let r2 = x[3] + x[0] * x[0] + x[1] * x[1] + x[2] * x[2];
	if !(r2 > 0.0) {
		return None;
	}
	let r = r2.sqrt();
	let rms = (pts.iter().map(|p| (dist(*p, c) - r).powi(2)).sum::<f64>() / n).sqrt();
	let c32 = [c[0] as f32, c[1] as f32, c[2] as f32];
	c32.iter().all(|v| v.is_finite()).then_some((c32, r as f32, rms as f32))
}

fn dist(p: [f32; 3], c: [f64; 3]) -> f64 {
	((p[0] as f64 - c[0]).powi(2) + (p[1] as f64 - c[1]).powi(2) + (p[2] as f64 - c[2]).powi(2)).sqrt()
}

/// Gauss-Jordan with partial pivoting on a 4 x 5 augmented matrix.
fn solve4(mut a: [[f64; 5]; 4]) -> Option<[f64; 4]> {
	for col in 0..4 {
		let piv = (col..4).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
		if a[piv][col].abs() < 1e-9 {
			return None;
		}
		a.swap(col, piv);
		for i in 0..4 {
			if i != col {
				let f = a[i][col] / a[col][col];
				for j in col..5 {
					a[i][j] -= f * a[col][j];
				}
			}
		}
	}
	Some(std::array::from_fn(|i| a[i][4] / a[i][i]))
}

/// The shield bubble among a field's water batches: (the batches that draw it, centre, radius). Small batches (each piece of a bubble
/// is at most its diameter across) are clustered by place, whatever their texture (the game's water textures animate: a texture key
/// is no bubble's name), and each cluster is tried as a sphere. Level water joining a cluster spoils the fit: the game's bubble stays.
pub fn find(batches: &[WaterBatch], hero: Option<[f32; 3]>) -> Option<(Vec<usize>, [f32; 3], f32)> {
	let hero = hero?; // [b138 SC] A-m2: no hero read yet = no bubble taken
	// Ignore additive arcs and destination masks crossing the shell.
	let transparent = |b: &WaterBatch| b.alpha & 0xff == 0x44 && b.verts.len() >= 4;
	if !batches.iter().any(|b| transparent(b) && b.verts.len() >= VERTS[0]) { return None; }
	let boxes: Vec<_> = batches.iter().map(|b| transparent(b).then(|| bbox(b)).flatten().filter(|(lo, hi)| {
		(0..3).all(|k| hi[k] - lo[k] <= 2.0 * R_RANGE[1]
			&& hi[k] >= hero[k] - 2.0 * R_RANGE[1] - HERO_DZ
			&& lo[k] <= hero[k] + 2.0 * R_RANGE[1] + HERO_DZ)
	})).collect();
	let mut group: Vec<usize> = (0..batches.len()).collect();
	fn root(g: &mut [usize], mut i: usize) -> usize {
		while g[i] != i {
			g[i] = g[g[i]];
			i = g[i];
		}
		i
	}
	for a in 0..batches.len() {
		if boxes[a].is_none() { continue; }
		for b in a + 1..batches.len() {
			if let (Some(x), Some(y)) = (boxes[a], boxes[b]) {
				if (0..3).all(|k| x.0[k] <= y.1[k] + JOIN && y.0[k] <= x.1[k] + JOIN) {
					let (ra, rb) = (root(&mut group, a), root(&mut group, b));
					group[ra] = rb;
				}
			}
		}
	}
	let mut roots: Vec<usize> = (0..batches.len()).filter(|&i| boxes[i].is_some()).map(|i| root(&mut group, i)).collect();
	roots.sort_unstable();
	roots.dedup();
	for r in roots {
		let idx: Vec<usize> = (0..batches.len()).filter(|&i| boxes[i].is_some() && root(&mut group, i) == r).collect();
		let pts: Vec<[f32; 3]> = idx.iter().flat_map(|&i| batches[i].verts.iter().map(|v| v.xyz)).collect();
		if !(VERTS[0]..=VERTS[1]).contains(&pts.len()) {
			continue;
		}
		let Some((c, r, rms)) = fit_sphere(&pts) else { continue };
		let (lo, hi) = pts.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[2]), h.max(p[2])));
		if (R_RANGE[0]..=R_RANGE[1]).contains(&r) && rms <= FIT_RMS * r && hi - lo >= TALL * r && near_hero(c, r, hero) {
			return Some((idx, c, r));
		}
	}
	None
}

/// Batches whose boxes come this close (m) are one cluster.
const JOIN: f32 = 0.5;

fn bbox(b: &WaterBatch) -> Option<([f32; 3], [f32; 3])> {
	let mut it = b.verts.iter().map(|v| v.xyz).filter(|p| p.iter().all(|v| v.is_finite()));
	let first = it.next()?;
	Some(it.fold((first, first), |(lo, hi), p| (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))))
}

/// [PC] `RAC_SHIELD_LOG=1`: one line per field (the bubble found or not, the track) for find-out runs.
fn log_on() -> bool {
	static L: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*L.get_or_init(|| std::env::var_os("RAC_SHIELD_LOG").is_some())
}

/// The bubble's life across frames. Times are the field clock (s): the field number x the field's length, plus the wall time since
/// that field came up (at most one field: smooth between fields, frozen with the game, the same in a tour's unpaced run).
struct Track {
	motion: Option<display::Motion>,
	/// The bubble drawn now / last: centre, radius.
	at: Option<([f32; 3], f32)>,
	since: Option<f32>,
	seen: Option<f32>,
	/// The drop started (the game's bubble is gone).
	gone: Option<f32>,
	hits: Vec<([f32; 3], f32)>,
	/// [b139 SR] Movers that rang the shell by touch: (record, clock of the ring).
	touched: Vec<(u32, f32)>,
	/// Movers of the last two fields (record, position) and the newest field number, its wall time and the clock.
	movers: [Vec<(u32, [f32; 3])>; 2],
	field: u64,
	field_at: Option<Instant>,
	clock: f32,
	logged: u64,
	seed: f32,
	/// [b138 SC] The hero's position of the last field (the bubble must lie round him).
	hero: Option<[f32; 3]>,
	tint: [f32; 3],
}

static TRACK: Mutex<Track> = Mutex::new(Track { motion: None, tint: [0.32, 0.68, 1.0], touched: Vec::new(), hero: None, at: None, since: None, seen: None, gone: None, hits: Vec::new(), movers: [Vec::new(), Vec::new()], field: 0, field_at: None, clock: 0.0, logged: 0, seed: 0.0 });

impl Track {
	/// A bubble seen (`Some`) or not in this redraw's water, at clock `now`.
	fn see(&mut self, found: Option<([f32; 3], f32)>, now: f32) {
		match found {
			Some((c, r)) => {
				// [b137 S2] a clock that runs back by a hair (the field clock's float rounding at a field change) is no new raise: only a
				// real jump back (BACK_S; a savestate load also clears `seen` in `publish`).
				let moved = self.at.is_some_and(|(o, r0)| (0..3).map(|k| (c[k] - o[k]).powi(2)).sum::<f32>().sqrt() > JUMP_R * r0); // [b138 SC] another bubble: a new raise, no jump
				let fresh = self.seen.is_none_or(|s| now - s > NEW_GAP_S || now + BACK_S < s) || self.gone.is_some_and(|g| now - g > NEW_GAP_S) || moved;
				if fresh || self.since.is_none() {
					self.since = Some(now);
					self.hits.clear();
					self.seed = (c[0] * 7.31 + c[1] * 3.17).fract().abs();
				}
				self.at = Some((c, r));
				self.seen = Some(now);
				self.gone = None;
			}
			None => {
				if self.at.is_some() && self.gone.is_none() {
					self.gone = Some(now);
				}
			}
		}
	}

	/// The engine's shield at clock `now` (None: no bubble, or the drop is over).
	fn shield(&mut self, now: f32, visible: f32, rgb: [f32; 3], gain: f32) -> Option<Shield> {
		self.hits.retain(|h| (0.0..HIT_S).contains(&(now - h.1)));
		let excess = self.hits.len().saturating_sub(HITS);
		self.hits.drain(..excess);
		let drop = self.gone.map_or(0.0, |g| ((now - g) / DROP_S).max(0.0));
		if drop >= 1.0 {
			(self.at, self.gone, self.since) = (None, None, None);
		}
		let (centre, r) = self.motion.as_ref().and_then(|m|m.shown).or(self.at)?;
		let mut hits = [None; HITS];
		for (k, h) in self.hits.iter().enumerate().take(HITS) {
			hits[k] = Some((h.0, (visible - h.1).max(0.0)));
		}
		// The raw field clock retains ownership of effects. Only the
        // ages sent to the shader follow the displayed fractional time.
        let drop = self.gone.map_or(0.0, |g| ((visible - g) / DROP_S).max(0.0));
        let up_s = self.since.map_or(10.0, |s| (visible - s).max(0.0));
		Some(Shield { centre, r, up_s, drop: drop.min(1.0), rgb, gain, hits, seed: self.seed })
	}
}

/// A scene transition must not carry a dissolving shell into the next level.
pub fn reset() {
	let mut t = TRACK.lock().unwrap_or_else(|e| e.into_inner());
	(t.at, t.hero, t.gone, t.since, t.seen) = (None, None, None, None, None);
	t.touched.clear();
	t.hits.clear();
	t.movers.iter_mut().for_each(Vec::clear);
	t.field_at = None;
	t.motion=None;
	t.field = 0;
	t.clock = 0.0;
	shieldfx::set_bubble_from(usize::MAX);
	shieldfx::set(&[]);
}

/// Return only the batches the Enhanced shield can replace.
pub fn note(batches: &[WaterBatch]) -> Vec<usize> {
    note_shown(batches,&[],0,None)
}

/// The caller supplies the field owning the displayed world, which may
/// differ from the latest water data used to choose the retail quads.
pub fn note_shown(batches:&[WaterBatch], fields:&[(u64,std::sync::Arc<Vec<WaterBatch>>)],
    target:u64, blend:Option<f32>) -> Vec<usize> {
	let mut t = TRACK.lock().unwrap_or_else(|e| e.into_inner());
	let found = if crate::wfx_option::enabled() && !batches.is_empty() { find(batches, t.hero) } else { None };
	let now = t.clock;
    let prior=t.since;
    let active=t.gone.is_none();
    t.see(found.as_ref().map(|f| (f.1, f.2)), now);
    if active && prior.is_some() && prior==t.since
        && let (Some((_,c,r)),Some(hero),Some(fraction))=(found.as_ref(),t.hero,blend)
        && knob("shield_phase",0.)>0.5 {
        let motion=t.motion.get_or_insert_default();
        motion.shown=motion.blend(fields,target,fraction,batches,(*c,*r),hero);
        if log_on() {
            eprintln!("shield display: target={target} alpha={fraction:.4} raw={c:?} shown={:?}",motion.shown);
        }
    } else { t.motion=None; }
	// The colour changes over the shell's lifetime. Preserve that cue on
	// the grid, impact light and final dissolve instead of forcing blue.
	if let Some(v) = found.as_ref().and_then(|f| f.0.first()).and_then(|&i| batches[i].verts.first()) {
		let peak = v.rgba[..3].iter().copied().max().unwrap_or(0).max(1) as f32;
		t.tint = std::array::from_fn(|i| (f32::from(v.rgba[i]) / peak).sqrt());
	}
	if log_on() && t.logged != t.field {
		t.logged = t.field;
		let small: Vec<(usize, u64, usize)> = batches.iter().enumerate().filter(|(_, b)| bbox(b).is_some_and(|(l, h)| (0..3).all(|k| h[k] - l[k] <= 6.0))).map(|(i, b)| (i, b.tex0, b.verts.len())).collect();
		eprintln!("shield: field {} batches {} small {small:x?} found {:?} draws {} at {:?} since {:?} gone {:?} clock {:.3}", t.field, batches.len(), found.as_ref().map(|f| (&f.0, f.1, f.2)), shieldfx::will_draw(), t.at, t.since, t.gone, now);
	}
	match found {
		Some((idx, ..)) if crate::wfx_option::enabled() && shieldfx::will_draw() => idx,
		_ => Vec::new(),
	}
}

/// ground_src.rs `game_field`, per redraw after water.rs: new field = hits from the movers; then the engine gets this frame's shield.
pub fn publish(field: u64, movers: &[(u32, [f32; 3], f32)], hero: Option<[f32; 3]>) {
    publish_phase(field, movers, hero, None)
}

/// The visual phase is optional. Simulation and event ownership never
/// depend on interpolated positions or the smoothed clock.
pub fn publish_phase(field:u64, movers:&[(u32,[f32;3],f32)], hero:Option<[f32;3]>, phase:Option<f32>) {
	let wall = Instant::now();
	let dt = crate::field::field_dt();
	let mut t = TRACK.lock().unwrap_or_else(|e| e.into_inner());
	t.hero = hero.or(t.hero); // keep the last centre while the hero is occluded
	if field != t.field {
		t.field_at = Some(wall);
		let now = field as f32 * dt;
		if now < t.clock - 1.0 {
			// an older field: the old bubble's times mean nothing now (F9 starts a new process, so this is only a guard)
			t.motion=None;
			(t.at, t.gone, t.since, t.seen) = (None, None, None, None);
			t.hits.clear();
		}
		let cur: Vec<(u32, [f32; 3])> = if t.at.is_some() { movers.iter().map(|m| (m.0, m.1)).collect() } else { Vec::new() };
		if let Some((c, r)) = t.at.filter(|_| t.gone.is_none()) {
			for d in hits(&t.movers, &cur, c, r) {
				t.hits.push((d, now));
			}
			t.touched.retain(|x| now - x.1 < TOUCH_GAP_S && now >= x.1);
			for (id, d) in touches(&t.movers[1], &cur, c, r) {
				if !t.touched.iter().any(|x| x.0 == id) {
					t.touched.push((id, now));
					t.hits.push((d, now));
				}
			}
		}
		t.movers = [std::mem::take(&mut t.movers[1]), cur];
		t.field = field;
	}
	let since = t.field_at.map_or(0.0, |a| wall.duration_since(a).as_secs_f32().min(dt));
	t.clock = next_clock(t.clock, field as f32 * dt + since);
	let now = t.clock;
	let tint = [knob("shield_r", t.tint[0]), knob("shield_g", t.tint[1]), knob("shield_b", t.tint[2])];
    let visible=phase.filter(|v|(0.0..=1.0).contains(v) && knob("shield_age",0.)>0.5)
        .map_or(now,|v|field as f32 * dt + v*dt);
	match t.shield(now, visible, tint, knob("shield_gain", 1.0)).filter(|_| crate::wfx_option::enabled()) {
		Some(s) => shieldfx::set(&[s]),
		None => shieldfx::set(&[]),
	}
}

/// Only the live visual skin and its lights use this interpolated centre.
pub(in crate::viewer) fn displayed_bubble() -> Option<([f32;3],f32)> {
    let t=TRACK.lock().unwrap_or_else(|e|e.into_inner());
    t.motion.as_ref().and_then(|m|m.shown).or(t.at).filter(|_|t.gone.is_none())
}

/// Raw sphere for hit tests and the simulation feed, never interpolated.
pub fn bubble() -> Option<([f32; 3], f32)> {
	let t = TRACK.lock().unwrap_or_else(|e| e.into_inner());
	t.at.filter(|_| t.gone.is_none())
}

fn knob(name: &str, v: f32) -> f32 {
	crate::devtune::f32(name, v)
}

/// The directions (unit, from the centre) of movers that vanished at the shell after flying at it: `prev` = the two older fields
/// ([0] older, [1] newer), `cur` = this field.
pub fn hits(prev: &[Vec<(u32, [f32; 3])>; 2], cur: &[(u32, [f32; 3])], c: [f32; 3], r: f32) -> Vec<[f32; 3]> {
	let d = |p: [f32; 3]| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt();
	let mut out = Vec::new();
	for &(id, p) in &prev[1] {
        let dp = d(p);
        if dp < HIT_SHELL[0] * r || dp > HIT_SHELL[1] * r { continue; }
		if cur.iter().any(|m| m.0 == id) {
			continue;
		}
		let Some(&(_, q)) = prev[0].iter().find(|m| m.0 == id) else { continue };
		if d(q) - dp < HIT_SPEED {
			continue;
		}
		// [b138 SC] it flew at the centre (not past it or along the shell)
		let step = [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
		let len = (step[0] * step[0] + step[1] * step[1] + step[2] * step[2]).sqrt();
		let aim = (step[0] * (c[0] - p[0]) + step[1] * (c[1] - p[1]) + step[2] * (c[2] - p[2])) / (len * dp).max(1e-6);
		if aim < HIT_AIM {
			continue;
		}
		out.push([(p[0] - c[0]) / dp, (p[1] - c[1]) / dp, (p[2] - c[2]) / dp]);
	}
	out
}

/// [b139 SR] Movers in the touch band round the shell this field that were not leaving it (`prev` = the last field's movers).
pub fn touches(prev: &[(u32, [f32; 3])], cur: &[(u32, [f32; 3])], c: [f32; 3], r: f32) -> Vec<(u32, [f32; 3])> {
	let d = |p: [f32; 3]| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt();
	let mut out = Vec::new();
	for &(id, p) in cur {
		let dp = d(p);
		if dp < TOUCH_SHELL[0] * r || dp > TOUCH_SHELL[1] * r {
			continue;
		}
		if prev.iter().find(|m| m.0 == id).is_some_and(|&(_, q)| d(q) + 0.02 < dp) {
			continue; // flying away
		}
		out.push((id, [(p[0] - c[0]) / dp, (p[1] - c[1]) / dp, (p[2] - c[2]) / dp]));
	}
	out
}
