//! Test one candidate against the live prefix. Only an append can consume space.
use super::super::{POS_LIMIT, TRI_LIMIT, Trace};
use crate::viewer::{
    frame_clock, framecsv,
    pose_cache::lean::{Form, Shell},
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;

type Point = [f32; 3];
type Face = (u32, [u32; 3]);

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Refusal {
    Points,
    Faces,
    Invalid,
}

pub(crate) fn check(
    used: (usize, usize),
    omitted: usize,
    points: usize,
    faces: usize,
    origin: Point,
    scale: f32,
) -> Result<(), Refusal> {
    if points > POS_LIMIT.saturating_sub(used.0) {
        return Err(Refusal::Points);
    }
    if faces > TRI_LIMIT.saturating_sub(used.1).saturating_sub(omitted) {
        return Err(Refusal::Faces);
    }
    if points < 3 || faces == 0 || !super::allowed(origin, scale) {
        return Err(Refusal::Invalid);
    }
    Ok(())
}

pub(in crate::viewer::studio::trace) fn possible(points: usize, faces: &[Face], axes: [Point; 3]) -> bool {
    axes.as_flattened().iter().all(|v| v.is_finite())
        && faces
            .iter()
            .any(|(_, f)| f.iter().all(|&i| (i as usize) < points))
}

/// Call after clear, immediately before the next ordered append. False saves ray-only work.
/// True still requires validation of the posed points. Never reserve space on a prediction.
pub fn admit_rays(
    scene: &Trace,
    points: usize,
    faces: &[Face],
    origin: Point,
    axes: [Point; 3],
    scale: f32,
) -> bool {
    !scene.admit
        || (check(
            scene.live(),
            scene.omitted,
            points,
            faces.len(),
            origin,
            scale,
        )
        .is_ok()
            && possible(points, faces, axes))
}

/// Only pass a complete, current CPU pose here. Lean spare arrays may contain old rows.
pub fn shell_reach(form: &Form, full: &[Point]) -> Option<f32> {
    let mut far = 0f32;
    for &i in &form.corners.at {
        let p = full.get(i)?;
        far = far.max(p[0] * p[0] + p[1] * p[1] + p[2] * p[2]);
    }
    Some(far.sqrt())
}

fn evaluate(
    admitted: bool,
    reach: impl FnOnce() -> Option<f32>,
    bend: impl FnOnce() -> Shell,
) -> Result<Shell, f32> {
    if !admitted && let Ok(Some(radius)) = catch_unwind(AssertUnwindSafe(reach)) {
        return Err(radius);
    }
    // The radius is also read by the shadow pass. Keep its exact CPU fallback.
    Ok(bend())
}

impl Trace {
    /// Supply the current shadow radius independently of the ray-only corners.
    /// A rejected shell must never be published as an empty pose cache hit.
    pub fn add_shell_with(
        &mut self,
        form: &Form,
        origin: Point,
        axes: [Point; 3],
        scale: f32,
        reach: impl FnOnce() -> Option<f32>,
        bend: impl FnOnce() -> Shell,
    ) -> f32 {
        let n = form.corners.at.len();
        let want = admit_rays(self, n, &form.faces, origin, axes, scale);
        match evaluate(want, reach, bend) {
            Ok(shell) => {
                self.add_shell(&shell.pts, form, origin, axes, scale);
                shell.reach
            }
            Err(radius) => {
                self.reject_shell(n, form, origin, scale);
                radius
            }
        }
    }

    pub(crate) fn reject_shell(&mut self, n: usize, form: &Form, origin: Point, scale: f32) {
        self.previous.appending();
        let why = check(
            self.live(),
            self.omitted,
            n,
            form.faces.len(),
            origin,
            scale,
        )
        .err()
        .unwrap_or(Refusal::Invalid);
        self.counts.offer(Some(n));
        self.counts.reject(why);
    }
}

#[derive(Default)]
pub(crate) struct Counts {
    enabled: bool,
    scenery: (usize, usize),
    offered: usize,
    shells: usize,
    min_shell: Option<usize>,
    accepted: usize,
    shell_in: usize,
    kept: usize,
    points_full: usize,
    faces_full: usize,
    invalid: usize,
}

impl Counts {
    pub fn begin(&mut self, enabled: bool) {
        *self = Self {
            enabled,
            ..Self::default()
        };
    }

    pub fn scenery(&mut self, prefix: (usize, usize)) {
        self.scenery = prefix;
    }

    pub fn offer(&mut self, shell: Option<usize>) {
        if !self.enabled {
            return;
        }
        self.offered += 1;
        if let Some(n) = shell {
            self.shells += 1;
            self.min_shell = Some(self.min_shell.map_or(n, |m| m.min(n)));
        }
    }

    pub fn reject(&mut self, why: Refusal) {
        if !self.enabled {
            return;
        }
        match why {
            Refusal::Points => self.points_full += 1,
            Refusal::Faces => self.faces_full += 1,
            Refusal::Invalid => self.invalid += 1,
        }
    }

    pub fn accept(&mut self, shell: bool, kept: bool) {
        if !self.enabled {
            return;
        }
        self.accepted += 1;
        self.shell_in += usize::from(shell);
        self.kept += usize::from(kept);
    }

    pub(in crate::viewer::studio::trace) fn report(
        &self,
        active: bool,
        live: (usize, usize),
        omitted: usize,
        slots: &[super::Slot],
    ) {
        if !self.enabled || !framecsv::events::enabled() {
            return;
        }
        let (p, t) = self.scenery;
        let pieces = slots.iter().filter(|s| s.state == super::State::In).count();
        let detail = format!(
            "field={} stamp={} active={} pieces={pieces} scenery_p={p} scenery_t={t} free_p={} free_t={} \
             offered={} admitted={} kept={} shells={} shell_in={} min_shell={} \
             point_cap={} face_cap={} invalid={} body_p={} body_t={} omitted={omitted}",
            framecsv::FIELD.load(Ordering::Relaxed),
            frame_clock::stamp(),
            active,
            POS_LIMIT - p,
            TRI_LIMIT - t,
            self.offered,
            self.accepted,
            self.kept,
            self.shells,
            self.shell_in,
            self.min_shell.unwrap_or(0),
            self.points_full,
            self.faces_full,
            self.invalid,
            live.0 - p,
            live.1 - t,
        );
        drop(framecsv::events::event("ray_admit", &detail, self.accepted));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::pose_cache::lean::Part;

    const ORIGIN: Point = [0.; 3];

    #[test]
    fn rejected_large_shell_leaves_room_for_the_next_body() {
        let prefix = (570_207, 190_069);
        assert_eq!(POS_LIMIT - prefix.0, 1_793);
        let decision = check(prefix, 0, 4_304, 1, ORIGIN, 1.);
        assert_eq!(decision, Err(Refusal::Points));
        let result = evaluate(
            decision.is_ok(),
            || Some(3.125),
            || panic!("bent a rejected shell"),
        );
        assert_eq!(result.err().map(f32::to_bits), Some(3.125f32.to_bits()));
        assert!(check(prefix, 0, 1_793, 1, ORIGIN, 1.).is_ok());
        assert_eq!(
            check(prefix, 0, usize::MAX, 1, ORIGIN, 1.),
            Err(Refusal::Points)
        );
    }

    #[test]
    fn source_face_budget_includes_compaction() {
        let used = (POS_LIMIT - 3, TRI_LIMIT - 301);
        assert!(check(used, 300, 3, 1, ORIGIN, 1.).is_ok());
        assert_eq!(check(used, 300, 3, 2, ORIGIN, 1.), Err(Refusal::Faces));
        assert_eq!(check(used, 0, 3, 0, ORIGIN, 1.), Err(Refusal::Invalid));
        assert_eq!(check(used, 0, 2, 1, ORIGIN, 1.), Err(Refusal::Invalid));
        for (origin, scale) in [(ORIGIN, f32::NAN), ([1e4; 3], 1.), (ORIGIN, 0.)] {
            assert_eq!(check(used, 0, 3, 1, origin, scale), Err(Refusal::Invalid));
        }
        let faces = [(0, [0, 1, 3]), (1, [0, 1, 2])];
        assert!(!possible(3, &faces[..1], [ORIGIN; 3]));
        assert!(possible(3, &faces, [ORIGIN; 3]));
        assert!(!possible(3, &faces, [[f32::NAN; 3]; 3]));
    }

    #[test]
    fn exact_reach_uses_only_shell_corners_and_requires_a_complete_source() {
        let mut corners = Part::default();
        corners.at = vec![2, 0, 3];
        let form = Form {
            corners,
            faces: Vec::new(),
            extra: Part::default(),
        };
        let full = [[-0., 0., 0.], [99.; 3], [3., 4., 0.], [f32::NAN; 3]];
        assert_eq!(shell_reach(&form, &full), Some(5.));
        assert_eq!(shell_reach(&form, &full[..3]), None);
        let original = || Shell {
            pts: vec![ORIGIN; 3],
            reach: 5.,
        };
        assert_eq!(evaluate(false, || None, original).ok().unwrap().reach, 5.);
        assert_eq!(
            evaluate(true, || panic!("redundant radius"), original)
                .ok()
                .unwrap()
                .pts
                .len(),
            3
        );
        #[cfg(panic = "unwind")]
        assert_eq!(
            evaluate(false, || panic!("radius"), original)
                .ok()
                .unwrap()
                .reach,
            5.
        );
    }

    #[test]
    fn counts_require_a_completed_append() {
        let mut counts = Counts::default();
        counts.begin(true);
        counts.offer(Some(4_304));
        counts.reject(Refusal::Points);
        counts.offer(Some(17));
        counts.reject(Refusal::Invalid);
        counts.offer(None);
        counts.accept(false, true);
        assert_eq!((counts.offered, counts.accepted, counts.kept), (3, 1, 1));
        assert_eq!(
            (counts.shells, counts.shell_in, counts.min_shell),
            (2, 0, Some(17))
        );
        assert_eq!((counts.points_full, counts.invalid), (1, 1));
        counts.begin(false);
        counts.offer(Some(8));
        counts.accept(true, false);
        assert_eq!(
            (counts.offered, counts.accepted, counts.min_shell),
            (0, 0, None)
        );
    }
}
