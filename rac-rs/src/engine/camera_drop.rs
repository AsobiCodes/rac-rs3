//! Keep a short sinking animation visible from the surface. The simulation
//! can move the body through a danger plane, but the follow boom must still
//! collide with the plane and the rim above the body.
use rac_formats::physics::{Hit, V3};

#[derive(Default)]
pub struct SurfacePivot {
    latch: Option<(u64, V3)>,
    fast_descent: bool,
}

impl SurfacePivot {
    /// Only start a hold when the feet actually cross a horizontal hazard.
    /// The caller supplies the world's hazard type and the segment query.
    /// This only returns the virtual target of the camera orbit.
    pub fn follow(
        &mut self,
        first: Option<(u64, V3)>,
        field: u64,
        feet: V3,
        upright: bool,
        kind: u8,
        cast: impl FnOnce(V3, V3) -> Option<Hit>,
    ) -> V3 {
        let prior = self.latch.take();
        let landed = std::mem::take(&mut self.fast_descent);
        let Some((_, last)) = first.filter(|&(n, _)| upright && n.checked_add(1) == Some(field)) else {
            return feet;
        };
        let dz = feet[2] - last[2];
        if dz > 0.015 || dz < -1.5 || (feet[0] - last[0]).hypot(feet[1] - last[1]) > 0.86 {
            return feet;
        }
        if let Some((at, point)) = prior {
            let below = point[2] - feet[2];
            if (0.0..2.6).contains(&below)
                && field.saturating_sub(at) <= 90
                && (point[0] - feet[0]).hypot(point[1] - feet[1]) <= 2.45
            {
                self.latch = prior;
                return point;
            }
            return feet;
        }
        // A fast approach can stop exactly on a hazard. The next step
        // crosses it at the slow rate of the sink animation. Remember the
        // approach for that one step only. Still require real submersion.
        self.fast_descent = dz <= -0.10;
        if !self.fast_descent && !(landed && dz < -0.001) {
            return feet;
        }
        let Some(hit) = cast(last, feet) else { return feet };
        if hit.kind != kind || hit.p[2] > last[2] || hit.p[2] <= feet[2] {
            return feet;
        }
        self.latch = Some((field, hit.p));
        hit.p
    }
}
