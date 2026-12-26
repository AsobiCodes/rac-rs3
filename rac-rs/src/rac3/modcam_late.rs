//! The same pad-field and drawn-view convention as R2. Keep the
//! original projection when replacing the eye and basis.
use crate::addrs::View;
use crate::modcam_pose::PITCH;
use rac_engine::camera_turn::late;
pub use late::{Ring, Turns, WallFrame, drive_of, tests_in, turn_since, want_of};

fn geometry(v: &View) -> late::View {
	late::View { eye: v.eye, basis: v.basis }
}

pub fn late_of(ring: &Ring, window: [f32; 2], v: View, field: u64, alpha: f32) -> Option<View> {
	let t = late::late_of(ring, window, geometry(&v), field, alpha, PITCH)?;
	Some(View { eye: t.eye, basis: t.basis, ..v })
}
