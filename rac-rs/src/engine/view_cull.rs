//! [PC] [b72 Q] R3-CORNERS, every game: the views the engine DRAWS, for the game-side visible lists.
//! A game decides what it draws (mobies, occlusion) for ITS camera. The engine draws the world from another one whenever frame
//! smoothing, the late look, a PC follow camera (R&C3 Modern: the drawn eye metres behind the game's, run `b72Q_z1`) or a wider
//! window moves it: whatever the game left out for its own view went missing at the edges of the drawn picture (pieces near the
//! corners and between the two eyes). `Gpu::set_clip_view` publishes the drawn view of every redraw here (render thread); a pack
//! asks `sees` (game thread) before it trusts the game's "not drawn" for a reason that is only a camera test (side / near plane,
//! occlusion of another eye). The last `KEEP` redraws count (the frames between two game fields), each widened by `WIDEN` and the
//! sphere grown by `GROW`. Cost: about 8 plane tests per asked object (well under 1 us); nothing when no pack asks.
use std::sync::Mutex;

/// Redraws kept (about two game fields at 240 Hz).
pub const KEEP: usize = 8;
/// Margin: sphere radius growth (m) and tangent factor.
pub const GROW: f32 = 0.5;
pub const WIDEN: f32 = 1.15;
/// The near plane of the test (m): a sphere wholly behind it is not seen.
const NEAR: f32 = 0.03;

/// One drawn view: eye (m), right / up / forward unit vectors, the horizontal and vertical half-angle tangents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
	pub eye: [f32; 3],
	pub s: [f32; 3],
	pub u: [f32; 3],
	pub f: [f32; 3],
	pub tx: f32,
	pub ty: f32,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl View {
	/// Whether a sphere (world centre `c`, radius `r`, metres) lies in this view's volume, widened by the margins.
	pub fn sees(&self, c: [f32; 3], r: f32) -> bool {
		let d = [c[0] - self.eye[0], c[1] - self.eye[1], c[2] - self.eye[2]];
		let (x, y, z) = (dot(self.s, d), dot(self.u, d), dot(self.f, d));
		let r = r.max(0.0) + GROW;
		if !(r.is_finite() && x.is_finite() && y.is_finite() && z.is_finite()) || z + r <= NEAR {
			return false;
		}
		let (tx, ty) = (self.tx * WIDEN, self.ty * WIDEN);
		let (sx, sy) = ((1.0 + tx * tx).sqrt(), (1.0 + ty * ty).sqrt());
		tx * z - (x.abs() - sx * r) >= 0.0 && ty * z - (y.abs() - sy * r) >= 0.0
	}
}

struct Ring {
	views: [Option<View>; KEEP],
	/// When each was drawn (`wanted`: how fast the view turns).
	times: [Option<std::time::Instant>; KEEP],
	at: usize,
	/// The kept views widened by `Ring::turn`, made once a redraw: `wanted` is asked for every object of the map.
	wide: [Option<View>; KEEP],
}

const EMPTY: Ring = Ring { views: [None; KEEP], times: [None; KEEP], at: 0, wide: [None; KEEP] };
static RING: Mutex<Ring> = Mutex::new(EMPTY);

/// Render thread, every redraw: the view drawn now (None = no world drawn: the ring is emptied and `sees` answers None).
pub fn publish(v: Option<View>) {
	let Ok(mut g) = RING.lock() else { return };
	match v {
		Some(v) => {
			let at = g.at;
			if at > 0 && g.views[(at - 1) % KEEP] == Some(v) {
				// The same view again (a paused picture): keep the older redraws. A view that has stood for a while turns no more: without
				// this the room to spare of the last turn, or of a cut, stayed for as long as the camera stood.
				if on() && g.times[(at - 1) % KEEP].is_some_and(|t| t.elapsed().as_secs_f32() > 2.0 * AHEAD) {
					g.wide = [None; KEEP];
					g.wide[0] = Some(v.wider(least()));
				}
				return;
			}
			g.views[at % KEEP] = Some(v);
			g.times[at % KEEP] = Some(std::time::Instant::now());
			g.at = at.wrapping_add(1);
			if on() {
				let spare = g.turn();
				g.wide = g.views.map(|v| v.map(|v| v.wider(spare)));
			}
		}
		None => *g = EMPTY,
	}
}

/// Game thread: whether any kept drawn view sees the sphere (metres). None = no drawn view (the pack keeps the game's verdict).
pub fn sees(c: [f32; 3], r: f32) -> Option<bool> {
	let g = RING.lock().ok()?;
	let mut any = None;
	for v in g.views.iter().flatten() {
		if v.sees(c, r) {
			return Some(true);
		}
		any = Some(false);
	}
	any
}

/// RAC_TUNE view_cull=1: what is drawn follows the engine's own camera with room to spare (`wanted`, coverage/ends.rs, partfx.rs, casting.rs).
pub fn on() -> bool {
	crate::devtune::f32("view_cull", 0.0) > 0.5
}

/// Seconds between the choice of the list and the last picture drawn with it.
const AHEAD: f32 = 0.08;
/// Turn (radians) that the room of `sees` itself (`WIDEN`, `GROW`) already holds, and the most that is added to it. A camera that stands
/// adds nothing: 4 degrees on top of that room were 57 of the 74 bodies more at save 0047, none of them in the picture (our own tool).
const SPARE: [f32; 2] = [0.04, 0.8];
/// RAC_TUNE view_cull_spare: angle (radians) that is added even while the camera stands.
fn least() -> f32 {
	crate::devtune::f32("view_cull_spare", 0.0).clamp(0.0, SPARE[1])
}
/// Beside the picture an object stays in the list only for its shadow and reflection: as far off as this many of its radii, at most so
/// many metres, and only while it is this many pixels large (RAC_TUNE view_cull_side). (Everything within 30 m on every side was 80 bodies more at save 0047.)
const REACH: [f32; 2] = [3.0, 8.0];
const SHADE_PX: f32 = 40.0;

impl Ring {
	/// The angle to spare: how far the view turns in `AHEAD` at the fastest pace of the kept redraws.
	fn turn(&self) -> f32 {
		let mut most = 0f32;
		for k in 1..KEEP.min(self.at) {
			let (a, b) = ((self.at - k) % KEEP, (self.at - k - 1) % KEEP);
			let (Some(v), Some(w), Some(s), Some(t)) = (self.views[a], self.views[b], self.times[a], self.times[b]) else { continue };
			let turn = dot(v.f, w.f).clamp(-1.0, 1.0).acos();
			most = most.max(turn / s.duration_since(t).as_secs_f32().max(0.002));
		}
		(most * AHEAD - SPARE[0]).clamp(least(), SPARE[1])
	}
	/// Whether a kept view sees the sphere, or will in a turn at the pace of now.
	fn soon(&self, c: [f32; 3], r: f32) -> bool {
		self.wide.iter().flatten().any(|v| v.sees(c, r))
	}
}

impl View {
	/// This view with `spare` radians more on every side.
	fn wider(self, spare: f32) -> View {
		let wide = |t: f32| (t.atan() + spare).min(1.45).tan();
		View { tx: wide(self.tx), ty: wide(self.ty), ..self }
	}
}

/// Whether the sphere is out of the picture and stays out for the next ones: only its shadow or its reflection can be seen, and the plain
/// body is enough for them. False without a drawn view.
pub fn aside(c: [f32; 3], r: f32) -> bool {
	RING.lock().is_ok_and(|g| g.at > 0 && !g.soon(c, r.max(0.0)))
}

/// Game thread: whether the sphere belongs into the list of the drawn view: seen by it, about to be seen in a turn, or so near to its
/// edge or its eye that its shadow or reflection can be seen. The pictures themselves are cut later, exactly. None = no drawn view.
pub fn wanted(c: [f32; 3], r: f32) -> Option<bool> {
	let g = RING.lock().ok()?;
	let last = (g.at > 0).then(|| g.views[(g.at - 1) % KEEP]).flatten()?;
	let r = r.max(0.0);
	if g.soon(c, r) {
		return Some(true);
	}
	let d: [f32; 3] = std::array::from_fn(|k| c[k] - last.eye[k]);
	let px = 2.0 * r * crate::viewer::fardraw::FOCAL / dot(d, d).sqrt().max(0.1);
	Some(px >= crate::devtune::f32("view_cull_side", SHADE_PX) && g.soon(c, r + (REACH[0] * r).min(REACH[1])))
}

/// How many times larger than on the plain view the newest drawn view shows things (aiming, scopes); at least 1.
pub fn zoom() -> f32 {
	let ty = RING.lock().ok().and_then(|g| (g.at > 0).then(|| g.views[(g.at - 1) % KEEP]).flatten()).map_or(1.0, |v| v.ty);
	(720.0 / crate::viewer::fardraw::FOCAL / ty.max(0.01)).clamp(1.0, 12.0)
}

/// The newest drawn eye (m).
pub fn eye() -> Option<[f32; 3]> {
	let g = RING.lock().ok()?;
	(g.at > 0).then(|| g.views[(g.at - 1) % KEEP]).flatten().map(|v| v.eye)
}

/// Whether the newest drawn eye lies more than `d` metres from the game's eye `game` (its occlusion verdicts are for another place).
pub fn apart(game: [f32; 3], d: f32) -> bool {
	eye().is_some_and(|e| {
		let v = [e[0] - game[0], e[1] - game[1], e[2] - game[2]];
		dot(v, v) > d * d
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ahead() -> View {
		// Looking along +x, up z, 16:9 at a vertical tangent of 0.476.
		View { eye: [0.0; 3], s: [0.0, -1.0, 0.0], u: [0.0, 0.0, 1.0], f: [1.0, 0.0, 0.0], tx: 0.476 * 16.0 / 9.0, ty: 0.476 }
	}

	#[test]
	fn the_drawn_view_sees_its_corners_and_not_behind() {
		let v = ahead();
		// Bottom-right corner of the picture 5 m ahead, a small piece just inside.
		assert!(v.sees([5.0, -5.0 * 0.84, -5.0 * 0.47], 0.1));
		// Just outside the corner but within the margin.
		assert!(v.sees([5.0, -5.0 * 0.95, 0.0], 0.1));
		// Far outside the side plane, and wholly behind the eye.
		assert!(!v.sees([5.0, -20.0, 0.0], 0.5));
		assert!(!v.sees([-3.0, 0.0, 0.0], 1.0));
		// A big piece whose centre is behind the eye but reaches in front.
		assert!(v.sees([-1.0, 0.0, -0.5], 2.0));
	}

	#[test]
	fn the_ring_answers_for_any_kept_redraw() {
		publish(None);
		assert_eq!(sees([5.0, 0.0, 0.0], 0.1), None);
		let a = ahead();
		let mut b = a;
		b.f = [0.0, 1.0, 0.0];
		b.s = [1.0, 0.0, 0.0];
		publish(Some(a));
		publish(Some(b));
		assert_eq!(sees([5.0, 0.0, 0.0], 0.1), Some(true));
		assert_eq!(sees([0.0, 5.0, 0.0], 0.1), Some(true));
		assert_eq!(sees([0.0, -5.0, 0.0], 0.1), Some(false));
		assert!(apart([10.0, 0.0, 0.0], 1.0) && !apart([0.5, 0.0, 0.0], 1.0));
		publish(None);
		assert_eq!(eye(), None);
	}

	#[test]
	fn beside_the_picture_only_what_throws_a_shadow_into_it() {
		let mut g = EMPTY;
		g.wide[0] = Some(ahead());
		// 15 m ahead, 5 m past the widened edge: not seen; the reach of a body of 2 m brings it in, that of a small one does not.
		let c = [15.0, -24.0, 0.0];
		assert!(!g.soon(c, 2.0) && g.soon(c, 8.0) && !g.soon(c, 1.2));
		// Behind the eye.
		assert!(!g.soon([-20.0, 0.0, 0.0], 4.0));
	}
}
