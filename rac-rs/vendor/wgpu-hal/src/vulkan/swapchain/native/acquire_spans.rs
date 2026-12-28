//! Per-swapchain diagnostics. No changes to image or semaphore ownership.

use super::{vk, NativeSwapchain};
use crate::vulkan::Fence;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::io::Write;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) type Submits = Arc<AtomicUsize>;
type Image = Result<(u32, bool), vk::Result>;
const LIMIT: Duration = Duration::from_millis(50);
const PROBE_NS: u64 = 4_000_000;

pub(super) struct Trace {
    pub(super) submits: Option<Submits>,
    probe: bool,
    presents: u64,
    last: Option<u64>,
    between: Option<u64>,
    writes: usize,
}

// Match devtune's last valid value without depending on the viewer.
fn enabled(tune: &str, key: &str) -> bool {
    tune.split(',')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(name, _)| name.trim() == key)
        .filter_map(|(_, value)| value.trim().parse::<f32>().ok())
        .next_back()
        .unwrap_or(1.0)
        > 0.5
}

impl Trace {
    pub(super) fn new(config: &crate::SurfaceConfiguration, images: usize) -> Option<Self> {
        let spans = std::env::var_os("RAC_ACQUIRE_SPANS")?;
        let tune = std::env::var("RAC_TUNE").unwrap_or_default();
        let detailed = enabled(&tune, "acquire_spans");
        if detailed && spans != "1" {
            return None;
        }
        let probe = detailed
            && cfg!(windows)
            && config.present_mode == wgt::PresentMode::Mailbox
            && enabled(&tune, "acquire_timeout")
            && std::env::var("RAC_ACQUIRE_PROBE").as_deref() == Ok("timeout");
        if detailed {
            let _ = writeln!(
                std::io::stderr(),
                "acq_config mode={:?} requested={} images={images} timeout_probe={probe}",
                config.present_mode,
                config.maximum_frame_latency + 1
            );
        }
        Some(Self {
            submits: detailed.then(|| Arc::new(AtomicUsize::new(0))),
            probe,
            presents: 0,
            last: None,
            between: None,
            writes: 0,
        })
    }

    pub(super) fn presented(&mut self, submitted: u64, writes: usize) {
        if let Some(count) = &self.submits {
            count.store(0, Relaxed);
            self.presents += 1;
            self.writes = writes;
            self.between = self.last.and_then(|last| submitted.checked_sub(last));
            self.last = Some(submitted);
        }
    }

    pub(super) fn begin<'a>(
        &'a self,
        swap: &'a NativeSwapchain,
        fence: &'a Fence,
        target: u64,
    ) -> Span<'a> {
        let start = Instant::now();
        let before = self.submits.as_ref().and_then(|_| latest(swap, fence));
        let reuse = if self.submits.is_some() {
            Instant::now()
        } else {
            start
        };
        Span {
            trace: self,
            swap,
            fence,
            start,
            reuse,
            driver: None,
            win: None,
            first_timeout: None,
            target,
            before,
        }
    }
}

fn latest(swap: &NativeSwapchain, fence: &Fence) -> Option<u64> {
    let device = &swap.device;
    // A diagnostic read must not replace the ordinary wait's error path.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fence.get_latest(
            &device.raw,
            device.extension_fns.timeline_semaphore.as_ref(),
        )
    }))
    .ok()?
    .ok()
}

pub(super) struct Span<'a> {
    trace: &'a Trace,
    swap: &'a NativeSwapchain,
    fence: &'a Fence,
    start: Instant,
    reuse: Instant,
    driver: Option<Instant>,
    win: Option<(Instant, u32)>,
    first_timeout: Option<Duration>,
    target: u64,
    before: Option<u64>,
}

fn slow(d: Duration) -> bool {
    d > LIMIT
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn number(n: Option<u64>) -> i128 {
    n.map_or(-1, i128::from)
}

impl Span<'_> {
    pub(super) fn driver(&mut self) {
        self.driver = Some(Instant::now());
    }

    pub(super) fn acquire(&mut self, ns: u64, call: impl FnMut(u64) -> Image) -> Image {
        acquire(self.trace.probe, ns, &mut self.first_timeout, call)
    }

    pub(super) fn windows(&mut self, index: u32) {
        self.win = Some((Instant::now(), index));
    }

    pub(super) fn finish(self, result: &Result<(u32, bool), crate::SurfaceError>) {
        let end = Instant::now();
        let driver = self.driver.unwrap_or(end);
        let win = self.win.map_or(end, |(t, _)| t);
        let parts = (driver - self.reuse, win - driver, end - win);
        let trace = self.trace;
        let Some(count) = &trace.submits else {
            if result.is_ok() {
                let _ = writeln!(
                    std::io::stderr(),
                    "acq_ns {} {} {}",
                    parts.0.as_nanos(),
                    parts.1.as_nanos(),
                    parts.2.as_nanos()
                );
            }
            return;
        };
        let duration = end - self.start;
        if !slow(duration) {
            return;
        }
        let unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let after = latest(self.swap, self.fence);
        let newer = after.zip(trace.last).map(|(a, b)| a.saturating_sub(b));
        let _ = writeln!(
            std::io::stderr(),
            "acq_ms unix_ms={:.3} reuse={:.3} driver={:.3} win={:.3} slot={} image={} images={} \
             target={} completed_before={} completed={} submits_since_present={} last_present_submit={} \
             completed_newer={} between_presents={} last_image_submits={} presents={} \
             query_ms={:.3} first_timeout_ms={:.3} error={:?}",
            ms(unix.saturating_sub(duration)), ms(parts.0), ms(parts.1), ms(parts.2),
            self.swap.next_acquire_index, number(self.win.map(|(_, i)| u64::from(i))),
            self.swap.images.len(), self.target, number(self.before), number(after),
            count.load(Relaxed), number(trace.last), number(newer), number(trace.between),
            trace.writes, trace.presents, ms(self.reuse - self.start),
            self.first_timeout.map_or(-1.0, ms), result.as_ref().err()
        );
    }
}

// TIMEOUT transfers no image and leaves both signal objects untouched.
fn acquire(
    probe: bool,
    ns: u64,
    timed_out: &mut Option<Duration>,
    mut call: impl FnMut(u64) -> Image,
) -> Image {
    if !probe || ns <= PROBE_NS {
        return call(ns);
    }
    let start = Instant::now();
    let result = call(PROBE_NS);
    if result != Err(vk::Result::TIMEOUT) {
        return result;
    }
    let elapsed = start.elapsed();
    *timed_out = Some(elapsed);
    let remaining = Duration::from_nanos(ns).saturating_sub(elapsed);
    if remaining.is_zero() {
        result
    } else {
        call(remaining.as_nanos() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_is_strict_without_rounding() {
        assert!(!slow(Duration::from_millis(50)));
        assert!(slow(Duration::from_nanos(50_000_001)));
    }

    #[test]
    fn switch_defaults_on_and_uses_last_valid_value() {
        assert!(enabled("", "acquire_spans"));
        assert!(!enabled(
            "acquire_spans=1, acquire_spans = 0,acquire_spans=x",
            "acquire_spans"
        ));
    }

    #[test]
    fn a_success_or_error_never_reuses_the_signal_objects() {
        for answer in [
            Ok((3, false)),
            Ok((2, true)),
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR),
        ] {
            let mut calls = 0;
            let mut timeout = None;
            let got = acquire(true, u64::MAX, &mut timeout, |ns| {
                assert_eq!(ns, PROBE_NS);
                calls += 1;
                answer
            });
            assert_eq!(got, answer);
            assert_eq!(calls, 1);
            assert_eq!(timeout, None);
        }
    }

    #[test]
    fn one_retry_only_after_timeout() {
        let mut calls = 0;
        let mut timeout = None;
        let got = acquire(true, u64::MAX, &mut timeout, |ns| {
            calls += 1;
            if calls == 1 {
                assert_eq!(ns, PROBE_NS);
                Err(vk::Result::TIMEOUT)
            } else {
                assert!(ns > PROBE_NS);
                Ok((0, false))
            }
        });
        assert_eq!(got, Ok((0, false)));
        assert_eq!(calls, 2);
        assert!(timeout.is_some());
    }

    #[test]
    fn original_budget_without_probe_or_with_short_timeout() {
        for (on, budget) in [(false, u64::MAX), (true, 1), (true, 0)] {
            let mut timeout = None;
            let got = acquire(on, budget, &mut timeout, |ns| {
                assert_eq!(ns, budget);
                Err(vk::Result::TIMEOUT)
            });
            assert_eq!(got, Err(vk::Result::TIMEOUT));
            assert_eq!(timeout, None);
        }
    }

    #[test]
    fn counts_are_per_swapchain_and_reset_at_present() {
        let count = Arc::new(AtomicUsize::new(2));
        let mut trace = Trace {
            submits: Some(count.clone()),
            probe: false,
            presents: 0,
            last: None,
            between: None,
            writes: 0,
        };
        trace.presented(80, 2);
        assert_eq!(count.load(Relaxed), 0);
        assert_eq!(trace.between, None);
        count.fetch_add(1, Relaxed);
        trace.presented(85, 1);
        assert_eq!(trace.between, Some(5));
        assert_eq!(trace.writes, 1);
        assert_eq!(trace.presents, 2);
        assert_eq!(count.load(Relaxed), 0);
    }
}
