//! Shared byte reservations and the window's single redraw allowance.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Maximum bytes in one encoded copy chunk, including padding.
pub const CHUNK_BYTES: usize = 256 << 10;
/// Maximum copy traffic handed over in one redraw.
pub const FRAME_BYTES: usize = 2 << 20;
pub const FRAME_TIME: Duration = Duration::from_micros(750);

/// All new host storage, including queue entries, snapshots and retirement.
pub static HOST: Limit = Limit::new(128 << 20);
/// Extra device storage, including staging and old banks awaiting retirement.
pub static DEVICE: Limit = Limit::new(64 << 20);

/// Process-wide so an outgoing scene cannot lend its bytes twice.
pub struct Limit {
    cap: usize,
    used: AtomicUsize,
}

/// Move with the allocation. Share one charge by Arc for shared storage.
#[must_use]
pub struct Charge {
    pool: &'static Limit,
    shared: Option<std::sync::Arc<Charge>>,
    bytes: usize,
}

impl Limit {
    const fn new(cap: usize) -> Self {
        Self {
            cap,
            used: AtomicUsize::new(0),
        }
    }

    /// Reserve before allocating. Overflow and pressure reject the offer.
    pub fn reserve(&'static self, bytes: usize) -> Option<Charge> {
        if bytes == 0 {
            return None;
        }
        self.used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                used.checked_add(bytes).filter(|&n| n <= self.cap)
            })
            .ok()?;
        Some(Charge {
            pool: self,
            bytes,
            shared: None,
        })
    }

    /// Includes cancelled work that still owns storage.
    pub fn used(&self) -> usize {
        self.used.load(Ordering::Acquire)
    }
}

impl Charge {
    pub fn retain(mut self, shared: Option<std::sync::Arc<Charge>>) -> Self {
        self.shared = shared;
        self
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        self.pool.used.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

/// One per window redraw. Never renew for another body in the same picture.
pub struct Redraw {
    start: Instant,
    remaining: usize,
}

impl Redraw {
    /// Start before the first poll or cleanup step.
    pub fn begin() -> Self {
        Self {
            start: Instant::now(),
            remaining: FRAME_BYTES,
        }
    }

    /// An unknown cost (zero) cannot authorize work.
    pub fn fits(&self, worst: Duration) -> bool {
        fits(self.start.elapsed(), worst)
    }

    /// Padded bytes left in this redraw.
    pub fn remaining(&self) -> usize {
        self.remaining
    }

    pub(super) fn sent(&mut self, bytes: usize) {
        self.remaining -= bytes;
    }
}

fn fits(elapsed: Duration, worst: Duration) -> bool {
    !worst.is_zero() && worst <= FRAME_TIME.saturating_sub(elapsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reservations_share_a_limit_until_the_last_owner_leaves() {
        static POOL: Limit = Limit::new(10);
        let pin = std::sync::Arc::new(POOL.reserve(7).unwrap());
        let old = pin.clone();
        assert!(POOL.reserve(4).is_none());
        assert!(POOL.reserve(usize::MAX).is_none());
        assert!(POOL.reserve(0).is_none());
        let rest = POOL.reserve(3).unwrap();
        drop(pin);
        assert_eq!(POOL.used(), 10);
        drop(old);
        assert_eq!(POOL.used(), 3);
        drop(rest);
        assert_eq!(POOL.used(), 0);
    }

    #[test]
    fn use_one_deadline_for_all_steps() {
        let us = Duration::from_micros;
        assert!(fits(us(500), us(250)));
        assert!(!fits(us(501), us(250)));
        assert!(!fits(us(0), Duration::ZERO));
        assert!(!fits(Duration::MAX, us(1)));
        assert!(!fits(us(1), Duration::MAX));
        let mut frame = Redraw::begin();
        frame.sent(CHUNK_BYTES);
        assert_eq!(frame.remaining(), FRAME_BYTES - CHUNK_BYTES);
    }
}
