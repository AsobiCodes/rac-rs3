//! Collect the scenery prefix while the owner evaluates poses.
use super::{Guest, Piece, Trace, kept};
use crate::viewer::{bgpool, framecsv::events, profile};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

const MIN_POINTS: usize = 16_000;
static FAILED: AtomicBool = AtomicBool::new(false);

fn active_points(parts: &[Piece], guests: &[Guest]) -> usize {
    guests
        .iter()
        .filter(|g| g.at.is_some())
        .filter_map(|g| {
            let i = parts.binary_search_by_key(&g.tie, |p| p.tie).ok()?;
            (!parts[i].faces.is_empty()).then_some(parts[i].points.len())
        })
        .sum()
}

impl Trace {
    pub(in crate::viewer) fn clear_beside<R>(&mut self, work: impl FnOnce() -> R) -> (R, bool) {
        if cfg!(panic = "abort")
            || bgpool::local_frame_threads() < 2
            || FAILED.load(Ordering::Relaxed)
            || crate::devtune::f32("ray_side", 0.) <= 0.5
            || crate::devtune::f32("moved_check", 0.) > 0.5
            || !(crate::devtune::f32("moved_keep", 1.) > 0.5)
        {
            return (work(), false);
        }
        let points = active_points(&self.moved.parts, &self.moved.guests);
        if points < MIN_POINTS {
            return (work(), false);
        }

        let _fork = profile::span("ray_fork");
        self.begin_clear();
        let groups = self.chunks.as_mut().map(|c| {
            let local = c.local();
            (&mut c.spans, local)
        });
        let previous = (crate::devtune::f32("moved_update", 1.) > 0.5).then(|| self.previous.scenery());
        let mut prefix = Prefix {
            parts: &self.moved.parts,
            guests: &self.moved.guests,
            era: self.moved.era,
            slots: &mut self.slots,
            out: kept::Out {
                pos: &mut self.pos,
                tri: &mut self.tri,
                groups,
            },
        };
        let retain = self.bodies.enabled();
        let result = prefix.run(work, points, &FAILED, |p| {
            if retain {
                let at = p.guests.iter().map(|g| (g.tie, g.at));
                kept::follow_tail(&mut p.out, p.parts, at, p.era, p.slots, true, previous);
            } else {
                p.follow(true, previous);
            }
        });
        self.after_scenery();
        (result, true)
    }
}

struct Prefix<'a> {
    parts: &'a [Piece],
    guests: &'a [Guest],
    era: u32,
    slots: &'a mut Vec<kept::Slot>,
    out: kept::Out<'a>,
}

impl Prefix<'_> {
    fn follow(&mut self, keep: bool, previous: Option<kept::Snapshot<'_>>) {
        let at = self.guests.iter().map(|g| (g.tie, g.at));
        kept::follow(&mut self.out, self.parts, at, self.era, self.slots, keep, previous);
    }

    fn run<R>(
        &mut self,
        work: impl FnOnce() -> R,
        points: usize,
        failed: &AtomicBool,
        collect: impl FnOnce(&mut Self) + Send,
    ) -> R {
        let label = events::enabled().then(|| {
            let (field, redraw) = bgpool::SCENE_DRAW.with(std::cell::Cell::get);
            format!("field={field} redraw={redraw} moved")
        });
        let label = label.as_deref().unwrap_or("");
        let _fork = events::event("ray_fork", label, points);
        let fork = profile::on().then(Instant::now);
        let mut times = None;
        let mut retry = false;
        let prefix = &mut *self;
        let task = || {
            let _event = events::event("ray_work", label, points);
            let start = fork.map(|_| Instant::now());
            retry = catch_unwind(AssertUnwindSafe(|| collect(prefix))).is_err();
            times = start.map(|start| (start, Instant::now()));
        };
        let (result, join) = rayon::in_place_scope(|scope| {
            scope.spawn(move |_| task());
            (work(), profile::span("ray_join"))
        });
        drop(join);
        if let (Some(fork), Some((start, end))) = (fork, times) {
            profile::span_add("ray_points", points as f32 * 1e-3);
            profile::span_add("ray_start", (start - fork).as_secs_f32() * 1e3);
            profile::span_add("ray_work", (end - start).as_secs_f32() * 1e3);
            profile::span_add("ray_last", (end - fork).as_secs_f32() * 1e3);
        }
        if retry {
            failed.store(true, Ordering::Relaxed);
            let _span = profile::span("ray_retry");
            let _event = events::event("ray_retry", label, points);
            // A fresh follow clears every output without swapping the buffers again.
            self.follow(false, None);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::reuse::Previous;
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    fn piece(tie: usize, x: f32) -> Piece {
        Piece {
            tie,
            centre: [1., -2., 3.],
            points: vec![[x, 1., -0.], [2., -1., 1.], [-1., 2., 3.]],
            faces: vec![(0, [0, 1, 2])],
        }
    }

    fn guest(tie: usize, x: Option<f64>) -> Guest {
        Guest {
            tie,
            at: x.map(|x| [0., 1., 0., -1., 0., 0., 0., 0., 1., x, 2., -3.]),
            cells: Default::default(),
        }
    }

    #[test]
    fn only_visible_parts_with_faces_count() {
        let mut parts = [piece(1, 1.), piece(3, 3.), piece(4, 4.)];
        parts[0].points.resize(MIN_POINTS - 1, [1.; 3]);
        parts[1].faces.clear();
        let guests = [
            guest(1, Some(1.)),
            guest(2, Some(2.)),
            guest(3, Some(3.)),
            guest(4, None),
        ];
        assert_eq!(active_points(&parts, &[]), 0);
        assert_eq!(active_points(&[], &guests), 0);
        assert_eq!(active_points(&parts, &guests), MIN_POINTS - 1);
        parts[0].points.push([2.; 3]);
        assert_eq!(active_points(&parts, &guests), MIN_POINTS);
    }

    #[derive(Default)]
    struct Buffers {
        pos: Vec<[f32; 3]>,
        tri: Vec<[u32; 3]>,
        slots: Vec<kept::Slot>,
        spans: Vec<kept::Span>,
    }

    impl Buffers {
        fn prefix<'a>(
            &'a mut self,
            parts: &'a [Piece],
            guests: &'a [Guest],
            era: u32,
            mode: Option<bool>,
        ) -> Prefix<'a> {
            Prefix {
                parts,
                guests,
                era,
                slots: &mut self.slots,
                out: kept::Out {
                    pos: &mut self.pos,
                    tri: &mut self.tri,
                    groups: match mode {
                        Some(local) => Some((&mut self.spans, local)),
                        None => None,
                    },
                },
            }
        }

        fn check(&self, expected: &Self) {
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&self.pos),
                bytemuck::cast_slice::<_, u8>(&expected.pos)
            );
            assert_eq!(self.tri, expected.tri);
            assert_eq!(self.slots.len(), expected.slots.len());
            assert_eq!(self.spans.len(), expected.spans.len());
            for (a, b) in self.spans.iter().zip(&expected.spans) {
                assert_eq!(a.points, b.points);
                assert_eq!(a.faces, b.faces);
                assert_eq!(a.matrix.map(f32::to_bits), b.matrix.map(f32::to_bits));
            }
            for range in self.spans.iter().map(|s| s.points.clone()).chain([0..self.pos.len()]) {
                let bounds = |b: &Self| {
                    kept::extent(&b.slots, &b.pos, &range).map(|(lo, hi)| (lo.map(f32::to_bits), hi.map(f32::to_bits)))
                };
                assert_eq!(bounds(self), bounds(expected));
            }
        }
    }

    fn collect_once(prefix: &mut Prefix<'_>, previous: kept::Snapshot<'_>, panic: bool) {
        let caller = std::thread::current().id();
        let calls = Rc::new(Cell::new(0));
        let failed = AtomicBool::new(false);
        let points = active_points(prefix.parts, prefix.guests);
        let result = prefix.run(
            || {
                assert_eq!(std::thread::current().id(), caller);
                calls.set(calls.get() + 1);
                calls.clone()
            },
            points,
            &failed,
            |p| {
                p.follow(true, Some(previous));
                if panic {
                    p.out.pos.clear();
                    p.out.tri.push([999; 3]);
                    p.slots.pop();
                    if let Some((spans, _)) = &mut p.out.groups {
                        spans.clear();
                    }
                    panic!("partial scenery");
                }
            },
        );
        assert!(Rc::ptr_eq(&calls, &result));
        assert_eq!(calls.get(), 1);
        assert_eq!(failed.load(Ordering::Relaxed), panic);
    }

    #[test]
    fn move_hide_return_and_change_era_between_records() {
        for mode in [None, Some(false), Some(true)] {
            let mut now = Buffers::default();
            let mut previous = Previous::default();
            let mut parts = [piece(1, 1.), piece(2, 2.)];
            for (i, x) in [Some(1.), Some(2.), Some(3.), None, Some(4.), Some(4.)]
                .into_iter()
                .enumerate()
            {
                let guests = [guest(1, x), guest(2, Some(5.))];
                let era = if i == 5 {
                    parts[1] = piece(2, 9.);
                    2
                } else {
                    1
                };
                previous.begin(&mut now.pos, &mut now.tri, &mut now.slots);
                let last = previous.scenery().pos.to_vec();
                collect_once(&mut now.prefix(&parts, &guests, era, mode), previous.scenery(), false);
                let mut expected = Buffers::default();
                expected.prefix(&parts, &guests, era, mode).follow(false, None);
                now.check(&expected);
                assert_eq!(previous.scenery().pos, last.as_slice());
                now.pos.push([100.; 3]);
                now.tri.push([0; 3]);
                if i < 2 {
                    assert!(previous.chunked().is_some());
                }
            }
            collect_once(&mut now.prefix(&parts, &[], 2, mode), previous.scenery(), false);
            now.check(&Buffers::default());
        }
    }

    #[cfg(panic = "unwind")]
    #[test]
    fn panic_rebuilds_only_the_current_prefix() {
        let parts = [piece(1, 1.), piece(2, 2.)];
        let guests = [guest(1, Some(8.)), guest(2, Some(5.))];
        for mode in [None, Some(false), Some(true)] {
            let mut now = Buffers::default();
            let mut previous = Previous::default();
            now.prefix(&parts, &guests[1..], 1, mode).follow(false, None);
            let last = now.pos.clone();
            assert!(previous.chunked().is_some());
            previous.begin(&mut now.pos, &mut now.tri, &mut now.slots);
            collect_once(&mut now.prefix(&parts, &guests, 1, mode), previous.scenery(), true);
            let mut expected = Buffers::default();
            expected.prefix(&parts, &guests, 1, mode).follow(false, None);
            now.check(&expected);
            assert_eq!(previous.scenery().pos, last.as_slice());
        }
    }
}
