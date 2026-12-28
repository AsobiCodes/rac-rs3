//! Ordered private copies. The presenter acknowledges GPU completion, including
//! when the window has already discarded the scene.

use super::{CHUNK_BYTES, Epoch, FRAME_BYTES, Redraw, Stale};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

const PENDING: u8 = 0;
const DONE: u8 = 1;
const LOST: u8 = 2;
pub(super) const MAX_PARTS: usize = 4 * FRAME_BYTES / CHUNK_BYTES;

/// Only the completion callback may call finish. Dropping an unsent job fails it.
pub(in crate::viewer) struct Signal(Arc<AtomicU8>);

impl Signal {
    /// Called after the last command in this submission has executed.
    pub(in crate::viewer) fn finish(self) {
        self.0.store(DONE, Ordering::Release);
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        let _ = self
            .0
            .compare_exchange(PENDING, LOST, Ordering::Release, Ordering::Relaxed);
    }
}

/// A prefix that must be queued in order or returned intact.
pub(in crate::viewer) struct Submission<T = wgpu::CommandBuffer> {
    epoch: Epoch,
    parts: Vec<(usize, T)>,
    signal: Signal,
}

impl<T> Submission<T> {
    pub(super) fn bytes(&self) -> usize {
        self.parts.iter().map(|(n, _)| *n).sum()
    }

    /// Presenter checks again before including this prefix in a real submit.
    pub(in crate::viewer) fn live(&self) -> bool {
        self.epoch.live()
    }

    /// Consume on the presenter. Retain the signal through device completion.
    pub(in crate::viewer) fn into_parts(self) -> (impl Iterator<Item = T>, Signal) {
        (self.parts.into_iter().map(|(_, cmd)| cmd), self.signal)
    }
}

/// A private batch has at most one prefix in flight.
pub(in crate::viewer) struct Copies<T = wgpu::CommandBuffer> {
    parts: VecDeque<(usize, T)>,
    patching: bool,
    flight: Option<Arc<AtomicU8>>,
}

impl<T> Copies<T> {
    /// Create on the builder, before recording any relocations.
    pub(in crate::viewer) fn new() -> Self {
        Self {
            parts: VecDeque::new(),
            patching: false,
            flight: None,
        }
    }

    /// Relocate immutable ranges before any overlapping patch.
    pub(in crate::viewer) fn relocate(&mut self, bytes: usize, cmd: T) -> Result<(), Stale> {
        if self.patching {
            return Err(Stale);
        }
        self.push(bytes, cmd)
    }

    /// Patch only private destinations. The first patch closes relocation.
    pub(in crate::viewer) fn patch(&mut self, bytes: usize, cmd: T) -> Result<(), Stale> {
        self.push(bytes, cmd)?;
        self.patching = true;
        Ok(())
    }

    fn push(&mut self, bytes: usize, cmd: T) -> Result<(), Stale> {
        if self.flight.is_some() || !(1..=CHUNK_BYTES).contains(&bytes) {
            return Err(Stale);
        }
        self.parts.push_back((bytes, cmd));
        Ok(())
    }

    pub(super) fn unsubmitted_bytes(&self) -> Option<usize> {
        self.flight
            .is_none()
            .then(|| self.parts.iter().map(|(bytes, _)| *bytes).sum())
    }

    /// A cancelled batch still holds its private ranges while this is true.
    pub(super) fn in_flight(&self) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|s| s.load(Ordering::Acquire) == PENDING)
    }

    fn settled(&self) -> Result<bool, Stale> {
        match self.flight.as_ref().map(|s| s.load(Ordering::Acquire)) {
            Some(PENDING) => Ok(false),
            Some(LOST) => Err(Stale),
            _ => Ok(true),
        }
    }

    pub(super) fn complete(&self) -> Result<bool, Stale> {
        Ok(self.settled()? && self.parts.is_empty())
    }

    pub(super) fn advance(
        &mut self,
        epoch: &Epoch,
        frame: &mut Redraw,
        allowed: bool,
        send: impl FnOnce(Submission<T>) -> Result<(), Submission<T>>,
    ) -> Result<bool, Stale> {
        if !epoch.live() {
            return Err(Stale);
        }
        if !self.settled()? {
            return Ok(false);
        }
        if self.parts.is_empty() || !allowed {
            return Ok(self.parts.is_empty());
        }
        let mut bytes = 0;
        let mut n = 0;
        for (size, _) in self.parts.iter().take(MAX_PARTS) {
            if *size > frame.remaining() - bytes {
                break;
            }
            bytes += *size;
            n += 1;
        }
        if n == 0 {
            return Ok(false);
        }
        let mark = Arc::new(AtomicU8::new(PENDING));
        let part = Submission {
            epoch: epoch.clone(),
            parts: self.parts.drain(..n).collect(),
            signal: Signal(mark.clone()),
        };
        let previous = self.flight.replace(mark);
        match send(part) {
            Ok(()) => {
                frame.sent(bytes);
            }
            Err(back) => {
                self.flight = previous;
                for chunk in back.parts.into_iter().rev() {
                    self.parts.push_front(chunk);
                }
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_gpu_completion_releases_the_next_prefix() {
        let epoch = Epoch::new(1, 2, 3);
        let mut c = Copies::new();
        assert_eq!(c.relocate(0, 0), Err(Stale));
        assert_eq!(c.patch(CHUNK_BYTES + 1, 0), Err(Stale));
        c.relocate(CHUNK_BYTES, 1).unwrap();
        c.patch(CHUNK_BYTES, 2).unwrap();
        assert_eq!(c.unsubmitted_bytes(), Some(2 * CHUNK_BYTES));
        assert_eq!(c.relocate(4, 3), Err(Stale));
        let mut frame = Redraw::begin();
        frame.sent(FRAME_BYTES - CHUNK_BYTES);
        let mut pending = None;
        c.advance(&epoch, &mut frame, true, Err).unwrap();
        assert_eq!(frame.remaining(), CHUNK_BYTES);
        c.advance(&epoch, &mut frame, true, |p| {
            let (commands, signal) = p.into_parts();
            assert_eq!(commands.collect::<Vec<_>>(), [1]);
            pending = Some(signal);
            Ok(())
        })
        .unwrap();
        assert_eq!(frame.remaining(), 0);
        assert!(c.in_flight());
        assert_eq!(c.unsubmitted_bytes(), None);
        let mut next = Redraw::begin();
        c.advance(&epoch, &mut next, true, |_| unreachable!()).unwrap();
        pending.take().unwrap().finish();
        assert_eq!(c.complete(), Ok(false));
        c.advance(&epoch, &mut next, true, |p| {
            let (commands, signal) = p.into_parts();
            assert_eq!(commands.collect::<Vec<_>>(), [2]);
            pending = Some(signal);
            Ok(())
        })
        .unwrap();
        assert_eq!(c.complete(), Ok(false));
        pending.take().unwrap().finish();
        assert_eq!(c.complete(), Ok(true));
        assert_eq!(c.patch(4, 4), Err(Stale));
    }

    #[test]
    fn small_mips_share_one_prefix_and_pay_for_padding() {
        let mut copies = Copies::new();
        for part in 0..MAX_PARTS + 1 {
            copies.patch(256, part).unwrap();
        }
        let mut frame = Redraw::begin();
        copies
            .advance(&Epoch::new(1, 2, 3), &mut frame, true, |prefix| {
                assert_eq!(prefix.bytes(), 256 * MAX_PARTS);
                let (commands, signal) = prefix.into_parts();
                assert!(commands.eq(0..MAX_PARTS));
                signal.finish();
                Ok(())
            })
            .unwrap();
        assert_eq!(frame.remaining(), FRAME_BYTES - 256 * MAX_PARTS);
        assert_eq!(copies.complete(), Ok(false));
    }

    #[test]
    fn lost_handoff_cannot_publish() {
        let epoch = Epoch::new(1, 2, 3);
        let mut c = Copies::new();
        c.patch(4, ()).unwrap();
        let mut f = Redraw::begin();
        c.advance(&epoch, &mut f, false, |_| unreachable!()).unwrap();
        assert_eq!(f.remaining(), FRAME_BYTES);
        c.advance(&epoch, &mut f, true, |p| {
            epoch.cancel();
            assert!(!p.live());
            Ok(())
        })
        .unwrap();
        assert_eq!(c.complete(), Err(Stale));
    }
}
