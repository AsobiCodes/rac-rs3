//! Copy large tie writes into private scratch before listing them.
use super::{Pending, TIE_STAGE_MIN as MIN_BYTES};
#[cfg(feature = "scene-winner")]
use crate::viewer::{bgpool, gpu_errors, metalpipe};
use crate::viewer::{frame_clock, framecsv, profile};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const PART_BYTES: usize = 256 << 10;

fn chunk_size(len: usize, threads: usize) -> Option<usize> {
    if len < MIN_BYTES || threads < 2 {
        return None;
    }
    let size = PART_BYTES.max(len.div_ceil(threads));
    (size < len).then_some(size)
}

impl<B: Clone, T: Clone> Pending<B, T> {
    #[cfg(feature = "scene-winner")]
    pub(in crate::viewer) fn stage_tie(&self, dst: &B, offset: u64, bytes: &[u8]) -> bool {
        static FAILED: AtomicBool = AtomicBool::new(false);
        if cfg!(panic = "abort") || bytes.len() < MIN_BYTES {
            return false;
        }
        let threads = bgpool::local_frame_threads();
        if threads < 2 || crate::devtune::f32("tie_stage", 0.) <= 0.5 {
            return false;
        }
        let generation = crate::serve::generation();
        let cancelled = || {
            crate::serve::generation() != generation
                || crate::serve::idle()
                || crate::quit::requested()
                || gpu_errors::stopped()
                || metalpipe::boot::groups::stopped()
        };
        self.stage_with(
            (dst, offset),
            bytes,
            threads,
            &FAILED,
            cancelled,
            <[u8]>::copy_from_slice,
        )
    }

    fn stage_with(
        &self,
        (dst, offset): (&B, u64),
        bytes: &[u8],
        threads: usize,
        failed: &AtomicBool,
        cancelled: impl Fn() -> bool,
        copy: impl Fn(&mut [u8], &[u8]) + Sync,
    ) -> bool {
        let Some(size) = chunk_size(bytes.len(), threads) else {
            return false;
        };
        if failed.load(Ordering::Acquire) || cancelled() {
            return false;
        }

        let stage = profile::span("ct_stage");
        let mut data = self.scratch(bytes.len());
        let parts = bytes.len().div_ceil(size);
        let timed = profile::on();
        let mut times = if timed {
            vec![(Duration::ZERO, Duration::ZERO); parts]
        } else {
            Vec::new()
        };
        let start = timed.then(Instant::now);
        let run = |out: &mut [u8], src: &[u8], time: Option<&mut (Duration, Duration)>| {
            if let (Some(t), Some(slot)) = (start, time) {
                slot.0 = t.elapsed();
                copy(out, src);
                slot.1 = t.elapsed();
            } else {
                copy(out, src);
            }
        };
        let mut join = None;
        let result = catch_unwind(AssertUnwindSafe(|| {
            let (own, rest) = data.split_at_mut(size);
            let (first, tail) = bytes.split_at(size);
            let mut slots = times.iter_mut();
            let own_time = slots.next();
            let run = &run;
            rayon::in_place_scope(|scope| {
                let mut complete = true;
                for (out, src) in rest.chunks_mut(size).zip(tail.chunks(size)) {
                    if cancelled() {
                        complete = false;
                        break;
                    }
                    let time = slots.next();
                    scope.spawn(move |_| run(out, src, time));
                }
                let complete = complete && !cancelled();
                if complete {
                    run(own, first, own_time);
                }
                join = Some(profile::span("ct_join"));
                complete
            })
        }));
        drop(join);
        drop(stage);

        let panicked = result.is_err();
        if panicked {
            failed.store(true, Ordering::Release);
        }
        let staged = matches!(result, Ok(true)) && !cancelled();
        if staged {
            let _issue = profile::span("ct_issue");
            self.write_owned(dst, offset, data);
        } else {
            self.give_back(data);
        }
        if timed {
            note(&times, staged, panicked, bytes.len(), offset);
        }
        staged
    }
}

fn note(times: &[(Duration, Duration)], staged: bool, panicked: bool, bytes: usize, offset: u64) {
    let &(start, end) = times.iter().max_by_key(|t| t.1).unwrap();
    profile::span_add("ct_start", start.as_secs_f32() * 1000.);
    profile::span_add("ct_last", end.as_secs_f32() * 1000.);
    profile::span_add("ct_parts", times.len() as f32 * 1e-3);
    if staged {
        profile::span_add("ct_stage_bytes", bytes as f32 * 1e-3);
    } else {
        profile::span_add("ct_retry", 1e-3);
        if panicked {
            profile::span_add("ct_panic", 1e-3);
        }
    }
    if framecsv::events::enabled() {
        let finished = times.iter().filter(|t| !t.1.is_zero()).count();
        let status = if staged {
            "staged"
        } else if panicked {
            "panic_retry"
        } else {
            "cancelled_retry"
        };
        let field = framecsv::FIELD.load(Ordering::Relaxed);
        let stamp = frame_clock::stamp();
        let detail = format!(
            "field={field} stamp={stamp} {status} offset={offset} finished={finished}/{} start_us={} last_us={}",
            times.len(),
            start.as_micros(),
            end.as_micros()
        );
        drop(framecsv::events::event("ct_copy", &detail, bytes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::qdefer::{Op, lock, must_settle, tests::Rec};
    use std::sync::atomic::AtomicUsize;

    fn in_pool(test: impl FnOnce() + Send) {
        rayon::ThreadPoolBuilder::new()
            .num_threads(3)
            .build()
            .unwrap()
            .install(test);
    }

    fn stage(p: &Pending<u32, u32>, bytes: &[u8], threads: usize) -> bool {
        p.stage_with(
            (&7, 64),
            bytes,
            threads,
            &AtomicBool::new(false),
            || false,
            <[u8]>::copy_from_slice,
        )
    }

    #[test]
    fn threshold_thread_limit_and_short_tail() {
        assert_eq!(chunk_size(MIN_BYTES, 0), None);
        assert_eq!(chunk_size(MIN_BYTES, 1), None);
        assert_eq!(chunk_size(MIN_BYTES - 1, 3), None);
        assert_eq!(chunk_size(MIN_BYTES, 3), Some(PART_BYTES));
        assert_eq!(chunk_size(MIN_BYTES + 1, 3), Some(PART_BYTES));
        assert_eq!(chunk_size(MIN_BYTES + 1, 2), Some(PART_BYTES + 1));
        in_pool(|| {
            let p = Pending::default();
            let data: Vec<_> = (0..5 * PART_BYTES + 7).map(|i| (i % 251) as u8).collect();
            assert!(!stage(&p, &data[..MIN_BYTES - 1], 3));
            assert!(!stage(&p, &data, 1));
            assert!(p.take().is_none() && lock(&p.scratch).is_empty());
            for n in [MIN_BYTES, MIN_BYTES + 1, data.len()] {
                let rec = Rec::default();
                assert!(stage(&p, &data[..n], 3));
                assert_eq!(p.listed_bytes(), n);
                let mut list = p.take().unwrap();
                assert_eq!(list.len(), 1);
                assert_eq!(list.own_bytes, n);
                assert!(list.data.is_empty());
                assert!(matches!(
                    list.ops[0],
                    Op::Own {
                        buf: 7,
                        offset: 64,
                        ..
                    }
                ));
                list.apply(&rec);
                assert_eq!(list.own_bytes, 0);
                assert!(lock(&p.scratch).is_empty());
                p.recycle(list);
                assert_eq!(lock(&p.scratch).len(), 1);
                assert_eq!(rec.0.into_inner(), [(7, 64, data[..n].to_vec())]);
            }
        });
    }

    #[test]
    fn previous_submit_then_skipped_frame_flushes_once_and_reuses_scratch() {
        in_pool(|| {
            let p = Pending::default();
            let rec = Rec::default();
            let first = vec![3; MIN_BYTES + 4];
            let next = vec![5; MIN_BYTES];
            assert!(stage(&p, &first, 3));
            let mut previous = p.take().unwrap();
            p.write_buffer(&7, 64, &[4; 4]);
            assert!(stage(&p, &next, 3));
            p.write_buffer(&7, 64, &[6; 4]);
            assert!(rec.0.borrow().is_empty());
            assert_eq!(p.listed_bytes(), next.len() + 8);
            assert!(!must_settle(p.listed_bytes(), false));
            assert!(must_settle(p.listed_bytes(), true));
            previous.apply(&rec);
            assert_eq!(rec.0.borrow().len(), 1);
            p.recycle(previous);
            p.flush(&rec);
            p.flush(&rec);
            assert_eq!(p.listed_bytes(), 0);
            assert_eq!(lock(&p.scratch).len(), 2);
            let fresh = vec![8; MIN_BYTES];
            assert!(stage(&p, &fresh, 2));
            assert_eq!(lock(&p.scratch).len(), 1);
            p.flush(&rec);
            assert_eq!(
                rec.0.into_inner(),
                [
                    (7, 64, first),
                    (7, 64, vec![4; 4]),
                    (7, 64, next),
                    (7, 64, vec![6; 4]),
                    (7, 64, fresh),
                ]
            );
        });
    }

    #[cfg(panic = "unwind")]
    #[test]
    fn worker_panic_joins_siblings_and_leaves_only_the_fallback() {
        in_pool(|| {
            let p: Pending<u32, u32> = Pending::default();
            let rec = Rec::default();
            let failed = AtomicBool::new(false);
            let completed = AtomicUsize::new(0);
            let mut data = vec![7; MIN_BYTES + 4];
            data[PART_BYTES] = 9;
            p.write_buffer(&1, 0, &[1; 4]);
            let staged = p.stage_with(
                (&2, 128),
                &data,
                3,
                &failed,
                || false,
                |out, src| {
                    out[0] = 0xff;
                    assert_ne!(src[0], 9, "fail in the second part");
                    out.copy_from_slice(src);
                    completed.fetch_add(1, Ordering::Relaxed);
                },
            );
            assert!(!staged && failed.load(Ordering::Acquire));
            assert_eq!(completed.load(Ordering::Relaxed), 2);
            assert_eq!(p.listed_bytes(), 4);
            assert_eq!(lock(&p.scratch).len(), 1);
            p.write_buffer(&2, 128, &data);
            assert!(!p.stage_with(
                (&3, 0),
                &data,
                3,
                &failed,
                || false,
                <[u8]>::copy_from_slice,
            ));
            p.flush(&rec);
            assert_eq!(rec.0.into_inner(), [(1, 0, vec![1; 4]), (2, 128, data)]);
        });
    }

    #[test]
    fn cancellation_stops_dispatch_and_joins_the_first_worker() {
        in_pool(|| {
            let p: Pending<u32, u32> = Pending::default();
            let failed = AtomicBool::new(false);
            let checks = std::cell::Cell::new(0);
            let completed = AtomicUsize::new(0);
            let staged = p.stage_with(
                (&1, 0),
                &vec![3; 3 * PART_BYTES],
                3,
                &failed,
                || {
                    checks.set(checks.get() + 1);
                    checks.get() >= 3
                },
                |out, src| {
                    out.copy_from_slice(src);
                    completed.fetch_add(1, Ordering::Relaxed);
                },
            );
            assert!(!staged && !failed.load(Ordering::Acquire));
            assert_eq!(completed.load(Ordering::Relaxed), 1);
            assert!(p.take().is_none());
            assert_eq!(lock(&p.scratch).len(), 1);
        });
    }

    #[test]
    fn cancellation_before_publication_discards_the_copy() {
        in_pool(|| {
            let p: Pending<u32, u32> = Pending::default();
            let failed = AtomicBool::new(false);
            let stop = AtomicBool::new(false);
            let data = vec![3; MIN_BYTES];
            let staged = p.stage_with(
                (&1, 0),
                &data,
                2,
                &failed,
                || stop.load(Ordering::Acquire),
                |out, src| {
                    out.copy_from_slice(src);
                    stop.store(true, Ordering::Release);
                },
            );
            assert!(!staged && !failed.load(Ordering::Acquire));
            assert!(p.take().is_none());
            assert_eq!(lock(&p.scratch).len(), 1);
            assert!(stage(&p, &data, 2));
        });
    }
}
