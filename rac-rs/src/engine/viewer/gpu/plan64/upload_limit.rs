//! The window hands one private prefix to the frame it is about to draw.
mod timing;

use super::transfer::Signal;
use super::{Charge, FRAME_TIME, HOST, Submission};
use crate::viewer::{Gpu, frame_clock, framecsv, gpu_errors};
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(super) const WIRED: bool = true;

const COMMANDS: usize = super::transfer::MAX_PARTS;
// Prefix allocation, extra command handles, callback and channel storage.
const HANDOFF: usize = 4096 + 3 * COMMANDS * size_of::<(usize, wgpu::CommandBuffer)>();
const FENCE: usize = 512;

struct Prefix<T = wgpu::CommandBuffer> {
    part: Submission<T>,
    queued: Instant,
    errors: u32,
    memory: Charge,
}

struct Reader {
    done: Arc<AtomicBool>,
    _memory: Charge,
}

impl Reader {
    fn new() -> Option<Self> {
        let memory = HOST.reserve(FENCE)?;
        Some(Self {
            done: Arc::new(AtomicBool::new(false)),
            _memory: memory,
        })
    }

    fn complete(self) {
        self.done.store(true, Ordering::Release);
    }

    fn arm(self, q: &wgpu::Queue) {
        q.on_submitted_work_done(move || self.complete());
    }
}

struct Pending {
    queue: wgpu::Queue,
    device: wgpu::Device,
    stamp: u64,
    drawing: bool,
    expected: usize,
    prefix: Prefix,
}

struct Window {
    reservation: Option<(Instant, Charge)>,
    pending: Option<Box<Pending>>,
    reader: Option<(wgpu::Queue, Reader)>,
    worst: Duration,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        reservation: None,
        pending: None,
        reader: None,
        worst: Duration::ZERO,
    }) };
}

// Submission hides the epoch. A presenter unwind must block even a later admit.
static FAILED: AtomicBool = AtomicBool::new(false);

fn usable() -> bool {
    !FAILED.load(Ordering::Acquire) && !gpu_errors::is_lost() && !gpu_errors::stopped()
}

fn miss(start: Instant) {
    framecsv::body(start, 0, start.elapsed(), 0, Duration::ZERO, None);
}

impl Window {
    fn skip(&mut self) {
        if let Some(old) = self.pending.take() {
            miss(old.prefix.queued);
        }
    }

    fn reserve(&mut self) -> Duration {
        // One structural batch is serviced once per redraw. A held picture
        // can bypass draw altogether, leaving the previous prefix here.
        self.skip();
        self.reservation = None;
        let start = Instant::now();
        let Some(memory) = HOST.reserve(HANDOFF) else {
            super::why::note("handoff_host", line!());
            miss(start);
            return Duration::ZERO;
        };
        if self.worst.is_zero() {
            // Measure the cold allocation path before allowing the first drain.
            let parts = Vec::<(usize, wgpu::CommandBuffer)>::with_capacity(COMMANDS);
            drop(std::hint::black_box((parts, Arc::new(0u8))));
            let measured = start.elapsed();
            if measured.is_zero() {
                return Duration::ZERO;
            }
            self.worst = measured.max(Duration::from_micros(50));
        }
        self.reservation = Some((Instant::now(), memory));
        self.worst
    }
}

/// Reserve before Copies allocates the prefix and its signal.
pub(super) fn handoff_cost() -> Duration {
    if !usable() || !super::enabled() {
        return Duration::ZERO;
    }
    WINDOW.with(|slot| slot.borrow_mut().reserve())
}

/// Fence the next actual frame. It follows even an unfinished deferred job.
pub(super) fn last_use(g: &Gpu) -> Option<Arc<AtomicBool>> {
    if !usable() || !super::enabled() {
        return None;
    }
    WINDOW.with(|slot| {
        let mut window = slot.borrow_mut();
        let queue = g.queue.raw();
        if let Some((q, reader)) = &window.reader {
            return (q == &queue).then(|| reader.done.clone());
        }
        let reader = Reader::new()?;
        let done = reader.done.clone();
        window.reader = Some((queue, reader));
        Some(done)
    })
}

pub(super) fn submit(g: &Gpu, part: Submission) -> Result<(), Submission> {
    WINDOW.with(|slot| {
        let mut window = slot.borrow_mut();
        let free = window.pending.is_none() && super::enabled();
        let prefix = Prefix::accept(part, window.reservation.take(), free)
            .inspect_err(|_| super::why::note("handoff_busy", line!()))?;
        let start = prefix.queued;
        window.pending = Some(Box::new(Pending {
            queue: g.queue.raw(),
            device: g.device.clone(),
            stamp: frame_clock::stamp(),
            drawing: false,
            expected: 0,
            prefix,
        }));
        let cost = start.elapsed();
        if cost < FRAME_TIME {
            window.worst = window.worst.max(cost);
        }
        if cost > FRAME_TIME {
            framecsv::body(start, -1, cost, 0, Duration::ZERO, None);
        }
        Ok(())
    })
}

/// Called even when qdefer has no writes.
pub(in crate::viewer) fn draw(q: &wgpu::Queue, skipped: bool) {
    WINDOW.with(|slot| {
        let mut window = slot.borrow_mut();
        window.reservation = None;
        let Some(p) = window.pending.as_mut().filter(|p| &p.queue == q) else {
            return;
        };
        if skipped || p.drawing || p.stamp != frame_clock::stamp() || !p.prefix.part.live() {
            window.skip();
        } else {
            p.drawing = true;
        }
    });
}

#[derive(Default)]
pub(in crate::viewer) struct Frame {
    prefix: Option<Box<Pending>>,
    reader: Option<Reader>,
}

/// Only a window frame takes work. Offscreen passes leave it in place.
pub(in crate::viewer) fn take(q: &wgpu::Queue, expected: usize) -> Frame {
    WINDOW.with(|slot| {
        let mut window = slot.borrow_mut();
        let mut frame = Frame::default();
        if let Some(p) = window.pending.as_mut().filter(|p| &p.queue == q) {
            if p.drawing {
                p.expected = expected;
                frame.prefix = window.pending.take();
            } else {
                window.skip();
            }
        }
        if window.reader.as_ref().is_some_and(|(owner, _)| owner == q) {
            frame.reader = window.reader.take().map(|(_, r)| r);
        }
        frame
    })
}

/// Called after the present thread has exited.
pub(in crate::viewer) fn close(q: &wgpu::Queue) {
    draw(q, true);
    let frame = take(q, 0);
    if !gpu_errors::is_lost() && !std::thread::panicking() {
        frame.arm(q);
    }
}

struct Completion {
    signal: Signal,
    _memory: Charge,
    errors: u32,
    queued: Instant,
    start: Instant,
    bytes_max: usize,
}

impl Completion {
    fn finish(self) {
        let ok = usable() && self.errors == gpu_errors::count();
        if ok {
            self.signal.finish();
        }
        framecsv::body(
            self.queued,
            if ok { 2 } else { 0 },
            self.start.elapsed(),
            self.bytes_max,
            Duration::ZERO,
            None,
        );
    }
}

impl<T> Prefix<T> {
    fn accept(
        part: Submission<T>,
        reservation: Option<(Instant, Charge)>,
        free: bool,
    ) -> Result<Self, Submission<T>> {
        let Some((queued, memory)) = reservation else {
            miss(Instant::now());
            return Err(part);
        };
        if !free || !usable() || !part.live() {
            miss(queued);
            return Err(part);
        }
        Ok(Self {
            part,
            queued,
            errors: gpu_errors::count(),
            memory,
        })
    }

    fn open(self, start: Instant) -> Option<(impl Iterator<Item = T>, Completion)> {
        if !self.part.live() || !usable() || self.errors != gpu_errors::count() {
            miss(self.queued);
            return None;
        }
        let bytes = self.part.bytes();
        let (commands, signal) = self.part.into_parts();
        let completion = Completion {
            signal,
            _memory: self.memory,
            errors: self.errors,
            queued: self.queued,
            start,
            bytes_max: bytes,
        };
        Some((commands, completion))
    }
}

// Rotate only the first half, after the hook boundary has been split off.
fn insert<T>(cmds: &mut Vec<T>, commands: impl Iterator<Item = T>, markers: Option<(T, T)>) -> usize {
    let before = cmds.len();
    let end = markers.map(|(first, last)| {
        cmds.push(first);
        last
    });
    let start = cmds.len();
    cmds.extend(commands);
    let count = cmds.len() - start;
    cmds.extend(end);
    let n = cmds.len() - before;
    cmds.rotate_right(n);
    count
}

impl Frame {
    fn arm(mut self, q: &wgpu::Queue) {
        if let Some(reader) = self.reader.take() {
            reader.arm(q);
        }
    }

    pub(in crate::viewer) fn check(&mut self, received: usize) {
        if self.prefix.as_ref().is_some_and(|p| p.expected != received)
            && let Some(p) = self.prefix.take()
        {
            miss(p.prefix.queued);
        }
    }

    fn prepare(&mut self, q: &wgpu::Queue, worker: bool) -> Option<(Instant, usize, Vec<wgpu::CommandBuffer>)> {
        let p = self.prefix.take()?;
        if !usable() || !p.prefix.part.live() || !super::enabled() {
            miss(p.prefix.queued);
            return None;
        }
        let queued = p.prefix.queued;
        let stamps = worker.then(|| timing::markers(&p.device, q, queued)).flatten();
        let mut private = Vec::with_capacity(COMMANDS + 2);
        let (commands, done) = p.prefix.open(Instant::now())?;
        insert(&mut private, commands, stamps);
        let bytes = done.bytes_max;
        private.last()?.on_submitted_work_done(move || done.finish());
        Some((queued, bytes, private))
    }

    /// Only the first submit carries copies. Its callback covers all older readers.
    pub(in crate::viewer) fn send(
        mut self,
        q: &wgpu::Queue,
        mut cmds: Vec<wgpu::CommandBuffer>,
        worker: bool,
        send: impl FnOnce(Vec<wgpu::CommandBuffer>),
    ) {
        if self.prefix.is_none() && self.reader.is_none() {
            return send(cmds);
        }
        let _guard = Watch;
        // A private recording failure leaves every original command intact.
        let sample = match catch_unwind(AssertUnwindSafe(|| self.prepare(q, worker))) {
            Ok(Some((queued, bytes, private))) => {
                insert(&mut cmds, private.into_iter(), None);
                Some((queued, bytes))
            }
            Ok(None) => None,
            Err(_) => {
                FAILED.store(true, Ordering::Release);
                None
            }
        };
        let start = Instant::now();
        send(cmds);
        if let Some((queued, bytes)) = sample {
            framecsv::body(
                queued,
                1,
                start.duration_since(queued),
                bytes,
                start.elapsed(),
                None,
            );
        }
        self.arm(q);
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        if std::thread::panicking() && (self.prefix.is_some() || self.reader.is_some()) {
            FAILED.store(true, Ordering::Release);
        }
    }
}

struct Watch;

impl Drop for Watch {
    fn drop(&mut self) {
        if std::thread::panicking() {
            FAILED.store(true, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::gpu::plan64::{CHUNK_BYTES, Copies, Epoch, FRAME_BYTES, Redraw, Stale};

    fn reservation() -> Option<(Instant, Charge)> {
        Some((Instant::now(), HOST.reserve(HANDOFF).unwrap()))
    }

    fn queued(epoch: &Epoch) -> (Copies<u8>, Prefix<u8>) {
        let mut copies = Copies::new();
        copies.relocate(32, 1).unwrap();
        copies.patch(64, 2).unwrap();
        let mut slot = None;
        let mut frame = Redraw::begin();
        copies
            .advance(epoch, &mut frame, true, |part| {
                slot = Some(Prefix::accept(part, reservation(), true)?);
                Ok(())
            })
            .unwrap();
        assert_eq!(frame.remaining(), FRAME_BYTES - 96);
        (copies, slot.unwrap())
    }

    #[test]
    fn refusal_restores_the_whole_prefix_and_the_redraw_allowance() {
        let epoch = Epoch::new(1, 2, 3);
        let mut copies = Copies::new();
        let full = FRAME_BYTES / CHUNK_BYTES;
        for n in 0..=full {
            copies.patch(CHUNK_BYTES, n).unwrap();
        }
        let mut frame = Redraw::begin();
        for (ticket, free) in [(None, true), (reservation(), false)] {
            copies
                .advance(&epoch, &mut frame, true, |part| {
                    Prefix::accept(part, ticket, free).map(drop)
                })
                .unwrap();
            assert_eq!(frame.remaining(), FRAME_BYTES);
            assert!(!copies.in_flight());
        }
        let mut completion = None;
        copies
            .advance(&epoch, &mut frame, true, |part| {
                let prefix = Prefix::accept(part, reservation(), true)?;
                let (commands, done) = prefix.open(Instant::now()).unwrap();
                assert!(commands.eq(0..full));
                completion = Some(done);
                Ok(())
            })
            .unwrap();
        assert_eq!(frame.remaining(), 0);
        let mut next = Redraw::begin();
        copies
            .advance(&epoch, &mut next, true, |_| unreachable!())
            .unwrap();
        completion.unwrap().finish();
        assert_eq!(copies.complete(), Ok(false));
        copies
            .advance(&epoch, &mut next, true, |part| {
                let prefix = Prefix::accept(part, reservation(), true)?;
                let (commands, done) = prefix.open(Instant::now()).unwrap();
                assert!(commands.eq([full]));
                done.finish();
                Ok(())
            })
            .unwrap();
        assert_eq!(copies.complete(), Ok(true));
    }

    #[test]
    fn hook_boundary_survives_timestamps_and_deferred_completion() {
        let epoch = Epoch::new(1, 2, 3);
        let (copies, prefix) = queued(&epoch);
        let (commands, done) = prefix.open(Instant::now()).unwrap();
        let mut frame = vec![3, 4, 5];
        let tail = frame.split_off(2);
        assert_eq!(insert(&mut frame, commands, Some((8, 9))), 2);
        assert_eq!(frame, [8, 1, 2, 9, 3, 4]);
        assert_eq!(tail, [5]);
        assert!(copies.in_flight());
        done.finish();
        assert_eq!(copies.complete(), Ok(true));
        let mut plain = vec![3];
        assert_eq!(insert(&mut plain, [1, 2].into_iter(), None), 2);
        assert_eq!(plain, [1, 2, 3]);
    }

    #[test]
    fn unsent_skips_reload_and_lost_callbacks_fail_closed() {
        let epoch = Epoch::new(1, 2, 3);
        let (skipped, p) = queued(&epoch);
        drop(p);
        assert_eq!(skipped.complete(), Err(Stale));
        let (lost, p) = queued(&epoch);
        let (_, done) = p.open(Instant::now()).unwrap();
        drop(done);
        assert_eq!(lost.complete(), Err(Stale));
        let (cancelled, p) = queued(&epoch);
        epoch.cancel();
        assert!(p.open(Instant::now()).is_none());
        assert_eq!(cancelled.complete(), Err(Stale));
    }

    #[test]
    fn reload_after_submit_keeps_the_flight_until_completion() {
        let epoch = Epoch::new(1, 2, 3);
        let (copies, p) = queued(&epoch);
        let (_, done) = p.open(Instant::now()).unwrap();
        epoch.cancel();
        assert!(copies.in_flight());
        done.finish();
        assert!(!copies.in_flight());
        assert!(!epoch.live());
    }

    #[test]
    fn submitting_or_losing_a_reader_marker_never_retires_a_draw() {
        let reader = Reader::new().unwrap();
        let old = reader.done.clone();
        let callback = move || reader.complete();
        assert!(!old.load(Ordering::Acquire));
        callback();
        assert!(old.load(Ordering::Acquire));
        let lost = Reader::new().unwrap();
        let old = lost.done.clone();
        drop(lost);
        assert!(!old.load(Ordering::Acquire));
    }
}
