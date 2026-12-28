//! The cursor ends the live prefix. The following rows belong to this allocation's last use.
use super::{POS_LIMIT, sound};
use rac_formats::mobies::MobyClass;
use std::mem::size_of;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Weak};

mod owner;
pub(in crate::viewer::studio::trace) use owner::Owner;
mod stream;
mod pack;
mod prep;

type Point = [f32; 3];
type Triangle = [u32; 3];
type Matrix = [[u32; 3]; 4];

// Each side has disjoint point ranges, at most POS_LIMIT * 12 bytes of source positions.
// Charge the weak class header and both reference counts against the row budget.
const CACHE_BYTES: usize = 8 * 1024 * 1024;
const ROW_BYTES: usize = CACHE_BYTES - POS_LIMIT * size_of::<Point>();
// Keep the same admission and reuse limit. Budget the extra owner tag
// and sample count separately (two words per row). Only one Weak is live.
const ORIGINAL_ROW: usize = size_of::<Row>() - size_of::<Owner>() + size_of::<Option<Weak<MobyClass>>>();
const MAX_ROWS: usize =
    ROW_BYTES / (ORIGINAL_ROW + size_of::<MobyClass>() + 4 * size_of::<usize>());

#[derive(Clone, Copy)]
pub(crate) struct Points<'a> {
    pub all: &'a [Point],
    pub samples: Option<&'a [usize]>,
}

impl<'a> Points<'a> {
    pub fn len(self) -> usize {
        self.samples.map_or(self.all.len(), |s| s.len())
    }

    fn same(self, old: &[Point]) -> bool {
        if let Some(samples) = self.samples {
            samples.len() == old.len()
                && samples.iter().zip(old).all(|(&i, p)| {
                    self.all
                        .get(i)
                        .is_some_and(|q| p.map(f32::to_bits) == q.map(f32::to_bits))
                })
        } else {
            bytemuck::cast_slice::<_, u8>(self.all) == bytemuck::cast_slice::<_, u8>(old)
        }
    }

    fn snapshot(self) -> Arc<[Point]> {
        match self.samples {
            Some(samples) => samples.iter().map(|&i| self.all[i]).collect(),
            None => Arc::from(self.all),
        }
    }

    pub fn place(
        self,
        pos: &mut Vec<Point>,
        rows: &[Point; 3],
        origin: &Point,
        local: bool,
    ) -> bool {
        match self.samples {
            Some(samples) => super::place(
                pos,
                samples.iter().map(|&i| &self.all[i]),
                rows,
                origin,
                local,
            ),
            None => super::place(pos, self.all.iter(), rows, origin, local),
        }
    }
}

pub(crate) struct Body<'a> {
    pub points: Points<'a>,
    pub faces: &'a [(u32, Triangle)],
    pub(in crate::viewer::studio::trace) owner: Owner,
    pub rows: [Point; 3],
    pub origin: Point,
    pub local: bool,
}

impl Body<'_> {
    fn matrix(&self) -> Matrix {
        [self.rows[0], self.rows[1], self.rows[2], self.origin].map(|p| p.map(f32::to_bits))
    }
}

#[derive(Clone)]
struct Row {
    // Copies of the same validated vertex and index ranges share one version.
    version: u64,
    topology: u64,
    points: Range<usize>,
    faces: Range<usize>,
    matrix: Matrix,
    // Local instances already have their exact source in the vertex buffer.
    source: Option<Arc<[Point]>>,
    owner: Owner,
}

impl Row {
    fn matches(
        &self,
        body: &Body<'_>,
        start: (usize, usize),
        pos: &[Point],
        tri: &[Triangle],
    ) -> bool {
        if (self.points.start, self.faces.start) != start
            || self.points.len() != body.points.len()
            || self.faces.len() != body.faces.len()
            || self.source.is_none() != body.local
        {
            return false;
        }
        let Some(old) = pos.get(self.points.clone()) else {
            return false;
        };
        let Some(indices) = tri.get(self.faces.clone()) else {
            return false;
        };
        if let Some(source) = &self.source {
            if self.matrix != body.matrix() || !body.points.same(source) {
                return false;
            }
        } else if !body.points.same(old)
            || (self.matrix != body.matrix() && !sound(old, &body.rows, &body.origin))
        {
            return false;
        }
        if let Some(same) = self.owner.topology(&body.owner) {
            return same;
        }
        // Only unfiltered, uncompacted rows are cached. Ignore texture numbers.
        indices
            .iter()
            .zip(body.faces)
            .all(|(out, (_, f))| out.map(|i| i - start.0 as u32) == *f)
    }
}

#[derive(Default)]
pub(crate) struct Bodies {
    pub(in crate::viewer::studio::trace) arrive: bool,
    pub(in crate::viewer::studio::trace) prep: bool,
    stream: bool,
    pack: bool,
    rows: Vec<Row>,
    used: usize,
    end: Option<(usize, usize)>,
}

impl Bodies {
    pub(in crate::viewer::studio::trace) fn extend_known(
        &self,
        old: &Self,
        mut known: Option<super::Known>,
    ) -> Option<super::Known> {
        if self.streaming() { return self.streamed_prefix(old, known); }
        let mut end = known.as_ref().map_or((0, 0), |k| (k.points, k.faces));
        for (a, b) in self
            .rows
            .iter()
            .take(self.used)
            .zip(old.rows.iter().take(old.used))
        {
            if a.version == 0
                || a.version != b.version
                || (a.points.start, a.faces.start) != end
                || a.points != b.points
                || a.faces != b.faces
            {
                break;
            }
            end = (a.points.end, a.faces.end);
            let k = known.get_or_insert_with(|| super::Known {
                points: 0,
                faces: 0,
                dirty: Vec::new(),
            });
            (k.points, k.faces) = end;
        }
        known
    }

    pub fn enabled(&self) -> bool {
        self.end.is_some()
    }

    pub fn begin(&mut self, enabled: bool) {
        self.rows.truncate(self.used);
        self.used = 0;
        self.end = enabled.then_some((0, 0));
        if !enabled {
            self.rows.clear();
        }
    }

    pub fn advance(&mut self, end: (usize, usize)) {
        if self.enabled() {
            self.end = Some(end);
        }
    }

    pub fn lengths(&self, pos: &[Point], tri: &[Triangle]) -> (usize, usize) {
        self.end.unwrap_or((pos.len(), tri.len()))
    }

    pub fn finish(&mut self, pos: &mut Vec<Point>, tri: &mut Vec<Triangle>) {
        if let Some((p, t)) = self.end {
            pos.truncate(p);
            tri.truncate(t);
            self.rows.truncate(self.used);
        }
    }

    fn push(&mut self, row: Row) {
        if self.rows.len() == self.rows.capacity() {
            self.rows.reserve_exact((MAX_ROWS - self.used).min(64));
        }
        self.rows.push(row);
        self.used += 1;
    }

    pub fn remember(&mut self, body: &Body<'_>, end: (usize, usize)) {
        let Some(start) = self.end else { return };
        self.end = Some(end);
        if self.used >= MAX_ROWS || end.1 - start.1 != body.faces.len() {
            return;
        }
        let saved = catch_unwind(AssertUnwindSafe(|| {
            let version = crate::viewer::pose_cache::new_token();
            self.push(Row {
                version,
                topology: version,
                points: start.0..end.0,
                faces: start.1..end.1,
                matrix: body.matrix(),
                source: (!body.local).then(|| body.points.snapshot()),
                owner: body.owner.clone(),
            })
        }));
        if saved.is_err() {
            // The original append has already produced the complete geometry.
            *self = Self::default();
        }
    }

    pub fn reuse(
        &mut self,
        body: &Body<'_>,
        pos: &mut Vec<Point>,
        tri: &mut Vec<Triangle>,
        previous: (&Bodies, &[Point], &[Triangle]),
    ) -> bool {
        let Some(start) = self.end else { return false };
        match catch_unwind(AssertUnwindSafe(|| {
            self.try_reuse(start, body, pos, tri, previous)
        })) {
            Ok(hit) => hit,
            Err(_) => {
                pos.truncate(start.0);
                tri.truncate(start.1);
                *self = Self::default();
                false
            }
        }
    }

    fn try_reuse(
        &mut self,
        start: (usize, usize),
        body: &Body<'_>,
        pos: &mut Vec<Point>,
        tri: &mut Vec<Triangle>,
        previous: (&Bodies, &[Point], &[Triangle]),
    ) -> bool {
        if self.streaming() && let Some(hit) = self.refresh(start, body, pos, tri, previous) {
            return hit;
        }
        if self.prep && self.used < MAX_ROWS && !matches!(&body.owner, Owner::Borrowed) {
            return self.prepare(start, body, pos, tri, previous);
        }
        if let Some(row) = self.rows.get(self.used)
            && row.matches(body, start, pos, tri)
        {
            self.end = Some((row.points.end, row.faces.end));
            self.used += 1;
            return true;
        }

        // Rebuilding an earlier mesh can discard the rest of this allocation.
        let (last, vertices, indices) = previous;
        let Some(row) = last.rows.get(self.used) else {
            return false;
        };
        if !row.matches(body, start, vertices, indices) {
            return false;
        }
        self.finish(pos, tri);
        pos.extend_from_slice(&vertices[row.points.clone()]);
        tri.extend_from_slice(&indices[row.faces.clone()]);
        self.end = Some((pos.len(), tri.len()));
        self.push(row.clone());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::reuse::Previous;
    use super::super::{Out, Piece, Slot, follow_tail, prefix};
    use super::*;

    const ROWS: [Point; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    const PTS: [Point; 3] = [[0., -0., 1.], [2., 1., 0.], [1., 2., 3.]];
    const FACES: [(u32, Triangle); 1] = [(0, [0, 1, 2])];

    fn body(local: bool) -> Body<'static> {
        Body {
            points: Points {
                all: &PTS,
                samples: None,
            },
            faces: &FACES,
            owner: Owner::Borrowed,
            rows: ROWS,
            origin: [0.; 3],
            local,
        }
    }

    #[derive(Default)]
    struct Frame {
        bodies: Bodies,
        pos: Vec<Point>,
        tri: Vec<Triangle>,
        slots: Vec<Slot>,
        previous: Previous,
    }

    impl Frame {
        fn clear(&mut self, scenery: &[Piece]) {
            self.finish();
            self.previous.begin_bodies(&mut self.bodies);
            self.previous
                .begin(&mut self.pos, &mut self.tri, &mut self.slots);
            self.bodies.begin(true);
            let guests = scenery.iter().map(|p| {
                (
                    p.tie,
                    Some([1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.]),
                )
            });
            let mut out = Out {
                pos: &mut self.pos,
                tri: &mut self.tri,
                groups: None,
            };
            follow_tail(&mut out, scenery, guests, 1, &mut self.slots, true, None);
            self.bodies.advance(prefix(&self.slots));
        }

        fn append(&mut self, b: &Body<'_>) -> bool {
            self.previous.appending();
            if self
                .bodies
                .reuse(b, &mut self.pos, &mut self.tri, self.previous.bodies())
            {
                return true;
            }
            self.finish();
            let base = self.pos.len() as u32;
            assert!(b.points.place(&mut self.pos, &b.rows, &b.origin, b.local));
            self.tri
                .extend(b.faces.iter().map(|(_, f)| f.map(|v| v + base)));
            self.bodies.remember(b, (self.pos.len(), self.tri.len()));
            false
        }

        fn finish(&mut self) {
            self.bodies.finish(&mut self.pos, &mut self.tri);
        }

        fn submit(&mut self) {
            self.finish();
            assert!(self.previous.chunked().is_some());
        }
    }

    #[test]
    fn both_allocations_and_skipped_redraws_keep_only_the_live_suffix() {
        let scenery = [Piece {
            tie: 3,
            centre: [0.; 3],
            points: PTS.to_vec(),
            faces: FACES.to_vec(),
        }];
        for local in [true, false] {
            let b = body(local);
            let mut f = Frame::default();
            f.clear(&scenery);
            assert!(!f.append(&b));
            assert!(!f.append(&b));
            f.submit();
            let expected = bytemuck::cast_slice::<_, u8>(&f.pos).to_vec();
            f.clear(&scenery);
            assert!(f.append(&b));
            assert!(f.append(&b));
            f.submit();
            assert_eq!(bytemuck::cast_slice::<_, u8>(&f.pos), expected.as_slice());
            f.clear(&scenery);
            assert_eq!(f.pos.len(), 9);
            assert_eq!(f.bodies.lengths(&f.pos, &f.tri), (3, 1));
            assert!(f.append(&b));
            assert_eq!(f.pos.len(), 9);
            f.finish();
            assert_eq!(f.tri, [[0, 1, 2], [3, 4, 5]]);
            f.clear(&[]);
            assert!(!f.append(&b));
            f.submit();
            assert_eq!(f.tri, [[0, 1, 2]]);
            f.clear(&[]);
            f.finish();
            assert!(f.pos.is_empty() && f.tri.is_empty());
        }
    }

    #[test]
    fn only_a_local_instance_can_move_without_rewriting() {
        for local in [false, true] {
            let mut f = Frame::default();
            let mut b = body(local);
            f.clear(&[]);
            assert!(!f.append(&b));
            f.submit();
            f.clear(&[]);
            b.origin[0] = 9.;
            assert_eq!(f.append(&b), local);
            assert_eq!(f.pos[0][0], if local { 0. } else { 9. });
            f.submit();
            f.clear(&[]);
            b.faces = &[(1, [1, 0, 2])];
            assert!(!f.append(&b));
            assert_eq!(f.tri, [[1, 0, 2]]);
        }
    }

    #[test]
    fn signed_zero_sampling_and_local_validation() {
        for local in [true, false] {
            let mut f = Frame::default();
            let mut b = body(local);
            f.clear(&[]);
            f.append(&b);
            f.clear(&[]);
            b.points.samples = Some(&[0, 1, 2]);
            assert!(f.append(&b));
            f.clear(&[]);
            b.points.samples = Some(&[1, 0, 2]);
            assert!(!f.append(&b));
            f.clear(&[]);
            let mut changed = PTS;
            changed[0][1] = 0.;
            let different = Body {
                points: Points {
                    all: &changed,
                    samples: b.points.samples,
                },
                ..b
            };
            assert!(!f.append(&different));
        }

        let mut f = Frame::default();
        let mut b = body(true);
        b.points.all = &[[2_000.; 3]; 3];
        f.clear(&[]);
        f.append(&b);
        f.clear(&[]);
        b.rows = ROWS.map(|r| r.map(|x| x * 64.));
        assert!(
            !f.bodies
                .reuse(&b, &mut f.pos, &mut f.tri, f.previous.bodies())
        );
    }

    #[test]
    fn only_a_contiguous_match_with_the_submission_is_known() {
        use super::super::{open_faces, open_points};
        let mut f = Frame::default();
        let mut b = body(false);
        f.clear(&[]);
        f.append(&b);
        f.append(&b);
        f.submit();
        f.clear(&[]);
        assert!(f.append(&b));
        b.origin[1] = 3.;
        assert!(!f.append(&b));
        let known = f.bodies.extend_known(f.previous.bodies().0, None);
        assert_eq!(open_points(known.as_ref(), &(0..6)), vec![3..6]);
        assert_eq!(open_faces(known.as_ref(), &(0..2)), 1..2);
        f.submit();
        f.clear(&[]);
        // The second row still matches this allocation but differs from the submission.
        b.origin[1] = 0.;
        assert!(f.append(&b));
        assert!(f.append(&b));
        let known = f.bodies.extend_known(f.previous.bodies().0, None);
        assert_eq!(open_points(known.as_ref(), &(0..6)), vec![3..6]);
        f.bodies.begin(false);
        assert!(!f.bodies.enabled());
        assert!(f.bodies.rows.is_empty());
        assert!(f.bodies.extend_known(f.previous.bodies().0, None).is_none());
    }

    #[test]
    fn cache_limit_does_not_limit_admission() {
        let mut f = Frame::default();
        let b = body(true);
        f.clear(&[]);
        for _ in 0..MAX_ROWS + 2 {
            assert!(!f.append(&b));
        }
        assert_eq!(f.bodies.rows.len(), MAX_ROWS);
        assert_eq!(f.bodies.lengths(&f.pos, &f.tri).1, MAX_ROWS + 2);
        f.submit();
        f.clear(&[]);
        assert!(f.append(&b));
        f.submit();
        f.previous.appending();
        assert!(f.previous.bodies().0.rows.is_empty());
    }
}
