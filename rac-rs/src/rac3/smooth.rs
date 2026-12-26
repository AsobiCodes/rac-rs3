//! [PC] [b16 O3b] R&C3 frame smoothing (pc_options `smoothing`, on by default; options.rs): on a display faster than the game's 50
//! fields a second each redraw draws the world between the field before the newest and the newest one, at the redraw's place between
//! their arrivals (one field of display latency, as R&C1's engine smoothing and R&C2's rac2/smooth.rs, whose maths this is). Blended:
//! the camera (eye, axes, focal lengths) and each moby drawn in both fields (same record and unit, `MobyRec::addr` + `class`):
//! position, axes, scale and its skinning matrices; rotations turn by quaternion slerp, so a fast bone keeps its size. Snaps (the
//! newest field drawn as is): a camera that moved more than `SNAP_DIST` m or turned past `SNAP_TURN` in one field (a cut, a
//! respawn), a moby that did so, a new moby, another level, a missing field. The GS picture (effects and HUD) stays the newest
//! field's; `matrix` gives the engine's overlay shader the rotation and eye shift between the newest and the shown camera, so the
//! effects follow the smoothed camera (`Gpu::set_retail_overlay_warp`). The PS2 picture (RAC3_PICTURE=gs, F1) has no world of its
//! own: [b17 F, RV16 B M2] build 16 fed a ZERO depth plane, which the engine's overlay shader takes as HUD everywhere (fd == 0 and
//! alpha 0), so nothing turned while each field paid the plane upload.
//! Nothing here reaches the game.

use crate::addrs::View;
use crate::scene::MobyRec;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Farthest move (metres) and least cos of the turn between two fields that still blends (R&C2's values).
const SNAP_DIST: f32 = 4.0;
const SNAP_TURN: f32 = 0.7;

/// The place (0..1 towards the newest field) the mobies of this redraw follow; None = the newest field as is. Set by
/// `Smooth::native` every redraw before `scene_draw::frame` reads it through `mobies`.
static BLEND: Mutex<Option<f32>> = Mutex::new(None);

/// [b17 F, RV16 B m2] The blended place of the last `Smooth::native` is nearer the field before the newest (t < 0.5): the parts drawn
/// from ONE field (the game's shadow volumes, moved ties, water) take that field then, so they stay within half a field of the
/// blended camera and mobies instead of running up to a whole field ahead. False = the newest field (no blend, t >= 0.5).
static NEAR_BACK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Interpolation used by the displayed camera, moving scenery and mobies.
pub fn fraction() -> Option<f32> {
	BLEND.lock().ok().and_then(|b| *b)
}

pub fn near_back() -> u64 {
	NEAR_BACK.load(std::sync::atomic::Ordering::Relaxed) as u64
}

/// Whether blend place `t` (None = no blend) draws the one-field parts from the field before the newest.
pub fn back_of(t: Option<f32>) -> bool {
	t.is_some_and(|t| t < 0.5)
}

/// The rotation / stretch splits of the two fields' mobies, made once per field (not at every redraw).
static DEC: Mutex<Option<Decs>> = Mutex::new(None);

/// The host's side: one per window.
#[derive(Default)]
pub struct Smooth {
	/// The newest GS field seen.
	newest: Option<u64>,
	/// [b159 V3-1] Where between the last two fields this redraw is (engine viewer/blend_clock.rs: even steps at every frame rate).
	clock: rac_engine::viewer::blend_clock::BlendClock,
	/// The PS2 picture's depth plane (all 0 = in front of everything).
	zero: Vec<f32>,
}

impl Smooth {
	/// A GS frame of `field` arrived (call where the host takes it).
	pub fn arrived(&mut self, field: u64) {
		self.newest = Some(field); // [b159 V3-1] the clock itself moves in `place` (it was here, even only with RAC3_R12_PHASE=1)
	}

	/// This redraw's place between the field before the newest and the newest (0..1; no field yet: the newest). Once per redraw.
	pub fn place(&mut self) -> f32 {
		if let Some(t) = forced_place() {
			return t;
		}
		self.newest.map_or(1.0, |f| self.clock.place(f, Instant::now(), rac_engine::field::field_dt())) // [b159 V3-1]
	}

	/// The native picture: the view to draw for the camera field `vfield` (`view` = the host's view for it, None = no world) and the
	/// overlay warp of this redraw. `on` = the Smoothing row and the game not frozen. Also sets the mobies' blend (`mobies`).
	/// [b20 C] `late` = a live world picture, not frozen: the shown view also turns by the mouse turn it does not hold yet
	/// (late_look.rs), with or without smoothing; the warp then carries the overlay along.
	pub fn native(&mut self, shared: &crate::shared::Shared, vfield: u64, view: Option<View>, on: bool, late: bool, capture_phase:Option<f32>) -> (Option<View>, Option<[f32; 20]>) {
		let pair = if on && view.is_some() { shared.native.lock().ok().filter(|s| s.live).and_then(|s| pair_at(&s.views, vfield)) } else { None };
		let Some((older, newest)) = pair else {
			set_blend(None);
			let Some(v) = view else { return (None, None) };
			let shown = crate::late_look::turn_view(v, vfield, None, late);
			return (Some(shown), if shown.eye == v.eye && shown.basis == v.basis { None } else { matrix(&v, &shown) });
		};
		let (shown, t) = pick(Some(older), Some(newest), capture_phase.unwrap_or_else(||self.place()));
		set_blend(t);
		let shown = crate::late_look::turn_view(shown.unwrap_or(newest), vfield, t, late);
		match t {
			Some(_) => (Some(shown), matrix(&newest, &shown)),
			None if shown.eye == newest.eye && shown.basis == newest.basis => (Some(newest), None),
			None => (Some(shown), matrix(&newest, &shown)),
		}
	}

	/// The PS2 picture's warp for the camera field `vfield`: the rotation from the newest camera to the smoothed one (no eye shift:
	/// the picture has no depth of its own). None = drawn as is. Feed `zero_plane` as the overlay depth while this is Some.
	pub fn ps2(&mut self, shared: &crate::shared::Shared, vfield: u64, on: bool) -> Option<[f32; 20]> {
		set_blend(None);
		if !on || !ps2_warp_on() {
			return None;
		}
		let (older, newest) = shared.native.lock().ok().filter(|s| s.live).and_then(|s| pair_at(&s.views, vfield))?;
		let (shown, t) = pick(Some(older), Some(newest), self.place());
		t?;
		rotation_only(matrix(&newest, &shown?)?)
	}

	/// The depth plane of a full PS2 picture (`Frame::overlay` false) while smoothing is `on`: `w` x `h` times `PS2_FAR` (a far
	/// depth: the engine's overlay shader turns texels with depth > 0 by the warp; 0 would read as HUD and stay put), so the warp,
	/// which works on the overlay depth path only, turns the whole picture. None = off (the default; RAC3_PS2_WARP=1 = on).
	pub fn zero_plane(&mut self, w: u32, h: u32, on: bool) -> Option<&[f32]> {
		if !on || !ps2_warp_on() {
			return None;
		}
		let n = (w * h) as usize;
		if self.zero.len() != n {
			self.zero = vec![PS2_FAR; n];
		}
		Some(&self.zero)
	}
}

/// [b17 F, RV16 B M2] The PS2 picture's constant depth for the warp: far, but below the engine's backdrop mark SPACE_MIN (1e8).
pub const PS2_FAR: f32 = 1.0e6;

/// RAC3_PS2_WARP=1 turns the PS2 picture's warp on.
fn ps2_warp_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_PS2_WARP").is_ok_and(|v| v.trim() == "1"))
}

/// [b72 W2] Find-out switch `RAC3_SMOOTH_T=0..1`: every redraw takes this place between the two fields instead of the clock's.
/// Hidden runs save only the redraw where the GS frame arrives (place ~ 0, the whole-field warp); with it a run shows the in-between
/// pictures the player's window shows (e.g. 0.25 / 0.5 / 0.75), field-locked. Unset = the clock (default).
fn forced_place() -> Option<f32> {
	static T: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
	*T.get_or_init(|| std::env::var("RAC3_SMOOTH_T").ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|t| t.is_finite()).map(|t| t.clamp(0.0, 1.0)))
}

fn set_blend(t: Option<f32>) {
	NEAR_BACK.store(back_of(t), std::sync::atomic::Ordering::Relaxed);
	if let Ok(mut b) = BLEND.lock() {
		*b = t;
	}
}

/// The views of exactly `field - 1` and `field` (a missing field is no blend).
fn pair_at(views: &VecDeque<(u64, View)>, field: u64) -> Option<(View, View)> {
	let prev = field.checked_sub(1)?;
	let find = |f: u64| views.iter().rev().find(|(x, _)| *x == f).map(|x| x.1);
	Some((find(prev)?, find(field)?))
}

/// The view to show between `older` and `newest` at `t` and the blend place (None: the newest as is, a camera cut or one missing).
fn pick(older: Option<View>, newest: Option<View>, t: f32) -> (Option<View>, Option<f32>) {
	match (older, newest) {
		(Some(a), Some(b)) if near(a.eye, b.eye) && same_axes(&a.basis, &b.basis) => (Some(view(&a, &b, t)), Some(t)),
		(_, b) => (b, None),
	}
}

fn view(a: &View, b: &View, t: f32) -> View {
	if !near(a.eye, b.eye) || !same_axes(&a.basis, &b.basis) {
		return *b;
	}
	let basis = blend_rows(&a.basis, &b.basis, t);
	View { eye: lerp3(a.eye, b.eye, t), basis, fx: lerp(a.fx, b.fx, t), fy: lerp(a.fy, b.fy, t), half: b.half }
}

/// [scene_draw::frame] The mobies of `field` (`list`, the newest) blended with those of `field - 1` at this redraw's place; `list` as
/// is when the camera does not blend or the field before is not kept.
pub fn mobies(shared: &crate::shared::Shared, field: u64, list: Arc<Vec<MobyRec>>) -> Arc<Vec<MobyRec>> {
	let Some(t) = BLEND.lock().ok().and_then(|b| *b) else { invalidate_plan(); return list };
	let Some(prev) = field.checked_sub(1) else { invalidate_plan(); return list };
	let older = {
		let Ok(s) = shared.native.lock() else { invalidate_plan(); return list };
		let find = |f: u64| s.mobies.iter().rev().find(|(x, _)| *x == f).map(|x| x.1.clone());
		// The list scene_draw got must be the exact field's (mobies_at falls back to an older one).
		if !find(field).is_some_and(|l| Arc::ptr_eq(&l, &list)) {
			invalidate_plan(); return list;
		}
		let Some(o) = find(prev) else { invalidate_plan(); return list };
		o
	};
	let Ok(mut d) = DEC.lock() else { return list };
	let d=d.get_or_insert_with(Decs::default);
    if let Some(plan)=&d.plan {
        if d.a.0==prev && d.b.0==field && Arc::ptr_eq(&plan.old,&older) && Arc::ptr_eq(&plan.new,&list) {
            return plan.draw(t);
        }
        if d.b.0!=prev || !Arc::ptr_eq(&plan.new,&older) { *d=Decs::default(); }
    }
    let (ca,cb)=d.pair(prev,field);
    let plan=RecordPlan::new(older,list,ca,cb);
    let result=plan.draw(t);
    d.plan=Some(plan);
    result
}

type Key = (u32, u32);

fn key(m: &MobyRec) -> Key {
	(m.addr, m.class)
}

include!("record_plan.rs");

fn prepared_moby(a:&MobyRec,b:&MobyRec,t:f32,p:&Prepared<Entry>)->MobyRec {
    let (da,db)=(&p.a,&p.b);
    let pose = match (&a.pose, &b.pose, &da.joints, &db.joints) {
		(Some(pa), Some(pb), Some(ja), Some(jb)) if pa.len() == pb.len() && ja.len() == pa.len() && jb.len() == pb.len() => {
			Some(p.pose(pb,|i| varying_joint(&pa[i], &pb[i], &ja[i], &jb[i], t)))
		}
		_ => b.pose.clone(),
	};
	let rows = unflat(&blend_joint(&flat(&a.rows), &flat(&b.rows), &da.rows, &db.rows, t));
	MobyRec { pos: lerp3(a.pos, b.pos, t), rows, scale: lerp(a.scale, b.scale, t), pose, ..b.clone() }
}

/// The caches of the older and the newest field; the newest's becomes the older's when the next field arrives.
#[derive(Default)]
struct Decs {
	plan:Option<RecordPlan>,
	a: (u64, Cache),
	b: (u64, Cache),
}

impl Decs {
	fn pair(&mut self, fa: u64, fb: u64) -> (&mut Cache, &mut Cache) {
		if self.b.0 != fb || self.a.0 != fa {
			let b = std::mem::take(&mut self.b);
			self.a = if b.0 == fa { b } else if self.a.0 == fa { std::mem::take(&mut self.a) } else { (fa, Cache::default()) };
			self.b = (fb, Cache::default());
		}
		(&mut self.a.1, &mut self.b.1)
	}
}

/// A moby's split matrices with what they were made from, so a changed record is noticed.
struct Entry {
	src_rows: M3,
	rows: Option<Split>,
	src_pose: Option<Arc<Vec<[f32; 12]>>>,
	joints: Option<Vec<Option<Split>>>,
}

impl Entry {
	fn of(m: &MobyRec) -> Entry {
		Entry { src_rows: m.rows, rows: split(&flat(&m.rows)), src_pose: m.pose.clone(), joints: m.pose.as_ref().map(|p| p.iter().map(split).collect()) }
	}

	fn matches(&self, m: &MobyRec) -> bool {
		self.src_rows == m.rows
			&& match (&self.src_pose, &m.pose) {
				(Some(x), Some(y)) => Arc::ptr_eq(x, y),
				(None, None) => true,
				_ => false,
			}
	}
}

#[derive(Default)]
struct Cache(HashMap<Key, Arc<Entry>>);

impl Cache {
	fn of(&mut self, m: &MobyRec) -> Arc<Entry> {
		let e = self.0.entry(key(m)).or_insert_with(|| Arc::new(Entry::of(m)));
		if !e.matches(m) {
			*e = Arc::new(Entry::of(m));
		}
		e.clone()
	}
}

type V3 = [f32; 3];
type M3 = [[f32; 3]; 3];

/// The 20 floats of `Gpu::set_retail_overlay_warp` (R&C2 ov_warp.rs): the rows of M (`dn = M * ds`: a direction of the shown camera
/// in view coordinates right, down, forward to the same direction in the newest camera), each padded to four, the tangents across the
/// picture (kx, ky, 0, 0), then the newest eye minus the shown eye in the shown view's axes (tx, ty, tz, 0). None when both are the same.
pub fn matrix(newest: &View, shown: &View) -> Option<[f32; 20]> {
	let col = |v: &View, j: usize| -> V3 { [v.basis[0][j], v.basis[1][j], v.basis[2][j]] };
	let mut m = [[0.0f32; 3]; 3];
	for (i, row) in m.iter_mut().enumerate() {
		for (j, x) in row.iter_mut().enumerate() {
			*x = dot(col(newest, i), col(shown, j));
		}
	}
	let k = [2.0 * newest.half[0] / newest.fx, 2.0 * newest.half[1] / newest.fy];
	let shown_k = [2.0 * shown.half[0] / shown.fx, 2.0 * shown.half[1] / shown.fy];
	let zoom = rac_engine::viewer::pace::presentation_fixes() && k != shown_k && shown_k.iter().all(|v| v.is_finite() && *v > 0.0);
	let ray = if zoom { shown_k } else { [0.0; 2] };
	let d = [newest.eye[0] - shown.eye[0], newest.eye[1] - shown.eye[1], newest.eye[2] - shown.eye[2]];
	let t = [dot(col(shown, 0), d), dot(col(shown, 1), d), dot(col(shown, 2), d)];
	if (!zoom && off_identity(&m) < 1e-5 && dot(t, t) < 1e-8) || !m.iter().flatten().chain(k.iter()).chain(t.iter()).all(|x| x.is_finite()) {
		return None;
	}
	// [b72 W2] w[19] = 1: the engine tests a warped effect texel with its depth in the SHOWN camera (ov_depth.rs; R&C2 sends 0).
	Some([m[0][0], m[0][1], m[0][2], 0.0, m[1][0], m[1][1], m[1][2], 0.0, m[2][0], m[2][1], m[2][2], 0.0, k[0], k[1], ray[0], ray[1], t[0], t[1], t[2], 1.0])
}

/// `matrix` without the eye shift (the PS2 picture: every texel turns as if far away); None when no rotation is left.
fn rotation_only(mut w: [f32; 20]) -> Option<[f32; 20]> {
	w[16..20].fill(0.0);
	w[14..16].fill(0.0); // Keep the optional flat-picture warp rotation-only.
	let m: M3 = std::array::from_fn(|i| [w[i * 4], w[i * 4 + 1], w[i * 4 + 2]]);
	(off_identity(&m) >= 1e-5).then_some(w)
}

fn off_identity(m: &M3) -> f32 {
	(0..3).flat_map(|i| (0..3).map(move |j| (i, j))).map(|(i, j)| (m[i][j] - if i == j { 1.0 } else { 0.0 }).abs()).sum()
}

/// The basis rows of two fields: the rotation turns (a per-element lerp shortens the rows by cos(turn / 2)).
fn blend_rows(a: &M3, b: &M3, t: f32) -> M3 {
	unflat(&blend_affine(&flat(a), &flat(b), t))
}

/// A 3x3 as a 3x4 with no translation, and back.
fn flat(m: &M3) -> [f32; 12] {
	std::array::from_fn(|i| if i % 4 == 3 { 0.0 } else { m[i / 4][i % 4] })
}

fn unflat(m: &[f32; 12]) -> M3 {
	std::array::from_fn(|r| [m[r * 4], m[r * 4 + 1], m[r * 4 + 2]])
}

/// `m3 = sign * R * S`: R a rotation (unit quaternion `q`), S the symmetric stretch of the polar decomposition; a mirrored matrix
/// (det < 0) is split as `-m3 = R * S` with `sign` -1 so it keeps its size too.
#[derive(Clone, Copy, Debug)]
struct Split {
	q: [f32; 4],
	s: M3,
	sign: f32,
}

/// The split of `m`; None for a singular matrix (a hidden joint) or one the iteration cannot settle.
fn split(m: &[f32; 12]) -> Option<Split> {
	let m = m3(m);
	let sign = if det3(&m) < 0.0 { -1.0 } else { 1.0 };
	let (r, s) = polar(&std::array::from_fn(|i| std::array::from_fn(|j| m[i][j] * sign)))?;
	Some(Split { q: rac_engine::viewer::smooth::quat_of(&col_major(&r)), s, sign })
}

/// Two 3x4 affine matrices at `t`: the rotation by slerp, the translation and the stretch linearly (uncached splits).
fn blend_affine(a: &[f32; 12], b: &[f32; 12], t: f32) -> [f32; 12] {
	blend_joint(a, b, &split(a), &split(b), t)
}

/// `blend_affine` with the splits of `a` and `b` given; a singular matrix or a pair of which only one is mirrored lerps.
fn blend_joint(a: &[f32; 12], b: &[f32; 12], sa: &Option<Split>, sb: &Option<Split>, t: f32) -> [f32; 12] {
    if rac_engine::viewer::pair_plan::unchanged(a,b) { return *b; }
    varying_joint(a,b,sa,sb,t)
}

fn varying_joint(a: &[f32; 12], b: &[f32; 12], sa: &Option<Split>, sb: &Option<Split>, t: f32) -> [f32; 12] {
    let lerped = || std::array::from_fn(|i| lerp(a[i], b[i], t));
	let (Some(sa), Some(sb)) = (sa, sb) else { return lerped() };
	if sa.sign != sb.sign {
		return lerped();
	}
	let r = quat_mat(&rac_engine::viewer::smooth::slerp(sa.q, sb.q, t));
	let s: M3 = std::array::from_fn(|i| std::array::from_fn(|j| lerp(sa.s[i][j], sb.s[i][j], t)));
	let m = mul3(&r, &s);
	let out: [f32; 12] = std::array::from_fn(|i| if i % 4 == 3 { lerp(a[i], b[i], t) } else { sa.sign * m[i / 4][i % 4] });
	if out.iter().all(|x| x.is_finite()) { out } else { lerped() }
}

/// The rotation matrix (rows) of a unit quaternion (x, y, z, w), the convention of `quat_of`.
fn quat_mat(q: &[f32; 4]) -> M3 {
	let [x, y, z, w] = *q;
	[
		[1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
		[2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
		[2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
	]
}

/// A rotation as the column-major 4x4 `quat_of` reads (columns 0..2 = the rotated basis).
fn col_major(r: &M3) -> [f32; 16] {
	std::array::from_fn(|i| match (i / 4, i % 4) {
		(3, 3) => 1.0,
		(c, k) if c < 3 && k < 3 => r[k][c],
		_ => 0.0,
	})
}

fn m3(a: &[f32; 12]) -> M3 {
	std::array::from_fn(|r| [a[r * 4], a[r * 4 + 1], a[r * 4 + 2]])
}

fn mul3(a: &M3, b: &M3) -> M3 {
	std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn det3(m: &M3) -> f32 {
	m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

/// The inverse transpose (cofactors over the determinant); None when singular.
fn inv_t(m: &M3) -> Option<M3> {
	let det = det3(m);
	if !(det.abs() > 1e-12) {
		return None;
	}
	let cof = |r: usize, c: usize| {
		let (r1, r2, c1, c2) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
		(m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]) / det
	};
	Some(std::array::from_fn(|r| std::array::from_fn(|c| cof(r, c))))
}

fn frob(m: &M3) -> f32 {
	m.iter().flatten().map(|x| x * x).sum::<f32>().sqrt()
}

/// Polar decomposition `m = R S` (scaled Newton iteration); None for a singular or mirrored matrix.
fn polar(m: &M3) -> Option<(M3, M3)> {
	if det3(m) <= 0.0 {
		return None;
	}
	let mut r = *m;
	for _ in 0..24 {
		let it = inv_t(&r)?;
		if det3(&r) <= 0.0 {
			return None;
		}
		let g = (frob(&it) / frob(&r)).sqrt();
		let next: M3 = std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (g * r[i][j] + it[i][j] / g)));
		let moved = (0..3).flat_map(|i| (0..3).map(move |j| (i, j))).map(|(i, j)| (next[i][j] - r[i][j]).abs()).fold(0.0, f32::max);
		r = next;
		if moved < 1e-6 {
			break;
		}
	}
	let rt: M3 = std::array::from_fn(|i| std::array::from_fn(|j| r[j][i]));
	let s = mul3(&rt, m);
	r.iter().flatten().chain(s.iter().flatten()).all(|x| x.is_finite()).then_some((r, s))
}

/// The view axes of two fields are close enough to blend (columns: right, down, forward; rows = world axes).
fn same_axes(a: &M3, b: &M3) -> bool {
	(0..3).all(|j| {
		let (ca, cb) = ([a[0][j], a[1][j], a[2][j]], [b[0][j], b[1][j], b[2][j]]);
		dot(ca, cb) >= SNAP_TURN * len(ca) * len(cb)
	})
}

fn near(a: V3, b: V3) -> bool {
	let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
	dot(d, d) <= SNAP_DIST * SNAP_DIST
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
	a + (b - a) * t
}

fn lerp3(a: V3, b: V3, t: f32) -> V3 {
	std::array::from_fn(|i| lerp(a[i], b[i], t))
}

fn dot(a: V3, b: V3) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn len(a: V3) -> f32 {
	dot(a, a).sqrt()
}

#[cfg(test)]
#[path = "smooth_tests.rs"]
mod tests;

pub(crate) fn invalidate_plan() { if let Ok(mut d)=DEC.lock() { *d=None; } }
