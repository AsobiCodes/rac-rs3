//! Timed tests on the same window, with the harness and pacing unchanged.

use super::Window;
use crate::viewer::framecsv;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use winit::dpi::PhysicalPosition;

enum Test {
    Move { original: PhysicalPosition<i32> },
    Pause,
}

pub(super) struct Probe {
    test: Test,
    start: Option<Instant>,
    next: usize,
    check: bool,
}

const MOVE: &[u64] = &[0, 25, 55];
const PAUSE: &[u64] = &[7, 13, 22, 32, 44];

fn due(times: &[u64], next: usize, elapsed: Duration) -> bool {
    times.get(next).is_some_and(|&sec| elapsed.as_secs() >= sec)
}

// Pair each log marker with an A row on the frame clock.
fn mark(window: &Window, event: &str, id: u8) {
    let now = Instant::now();
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    framecsv::present_step('A', now, f32::from(id));
    let _ = writeln!(
        std::io::stderr(),
        "acq_mark unix_ms={:.3} A={id} event={event} position={:?} size={:?} visible={:?} minimized={:?} focus={}",
        unix.as_secs_f64() * 1000.0,
        window.outer_position().ok(),
        window.inner_size(),
        window.is_visible(),
        window.is_minimized(),
        window.has_focus()
    );
}

impl Probe {
    pub(super) fn new(window: &Window) -> Option<Self> {
        catch_unwind(AssertUnwindSafe(|| Self::open(window))).unwrap_or(None)
    }

    fn open(window: &Window) -> Option<Self> {
        if std::env::var("RAC_ACQUIRE_SPANS").as_deref() != Ok("1")
            || crate::devtune::f32("acquire_spans", 1.0) <= 0.5
        {
            return None;
        }
        mark(window, "start", 1);
        let test = match std::env::var("RAC_ACQUIRE_PROBE").as_deref() {
            Ok("window")
                if cfg!(windows)
                    && std::env::var("RAC_TEST_WINDOW").as_deref() == Ok("hidden")
                    && crate::devtune::f32("acquire_window", 1.0) > 0.5 =>
            {
                Test::Move {
                    original: window.outer_position().ok()?,
                }
            }
            Ok("pause") if crate::devtune::f32("acquire_pause", 1.0) > 0.5 => Test::Pause,
            _ => return None,
        };
        Some(Self {
            test,
            start: None,
            next: 0,
            check: false,
        })
    }

    pub(super) fn step(&mut self, window: &Window) -> bool {
        catch_unwind(AssertUnwindSafe(|| self.advance(window))).unwrap_or(false)
    }

    fn advance(&mut self, window: &Window) -> bool {
        let elapsed = self.start.get_or_insert_with(Instant::now).elapsed();
        if self.check {
            mark(window, "check", 10 + self.next as u8);
            self.check = false;
        }
        let times = match self.test {
            Test::Move { .. } => MOVE,
            Test::Pause => PAUSE,
        };
        if !due(times, self.next, elapsed) {
            return self.next < times.len();
        }
        match self.test {
            Test::Move { original } => match self.next {
                0 => mark(window, "offscreen", 2),
                1 => {
                    mark(window, "move_onscreen", 3);
                    window.set_outer_position(PhysicalPosition::new(0, 0));
                    self.check = true;
                }
                _ => {
                    mark(window, "restore", 4);
                    window.set_outer_position(original);
                    self.check = true;
                }
            },
            Test::Pause => {
                mark(window, "pause_45ms", 20 + self.next as u8);
                std::thread::sleep(Duration::from_millis(45));
            }
        }
        self.next += 1;
        self.check || self.next < times.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_move_each_way_then_stop() {
        let mut next = 0;
        for sec in [0, 1, 24, 25, 26, 54, 55, 59, 90] {
            if due(MOVE, next, Duration::from_secs(sec)) {
                assert_eq!(sec, [0, 25, 55][next]);
                next += 1;
            }
        }
        assert_eq!(next, 3);
    }
}
