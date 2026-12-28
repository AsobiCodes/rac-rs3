//! One summary per drain. Keep formatting and the CSV lock out of the write loop.
use super::Op;
use crate::viewer::{framecsv::events, profile::thread_cycles};
use std::time::{Duration, Instant};

pub(super) type Site = &'static std::panic::Location<'static>;

pub(in crate::viewer) fn enabled() -> bool {
    events::enabled() && crate::devtune::f32("submit_trace", 1.) > 0.5
}

pub(in crate::viewer) fn event<'a>(
    kind: &'a str,
    detail: &'a str,
    count: usize,
) -> Option<events::Event<'a>> {
    if enabled() {
        events::event(kind, detail, count)
    } else {
        None
    }
}

pub(super) struct Sample {
    site: Site,
    kind: &'static str,
    bytes: usize,
    offset: u64,
    index: usize,
    start: Instant,
    cycles: u64,
}

pub(super) struct Trace {
    route: &'static str,
    requested: usize,
    arena: usize,
    capacity: usize,
    counts: [(usize, usize); 5],
    slowest: Option<(Duration, u64, Sample)>,
}

impl Trace {
    pub(super) fn new(route: &'static str, requested: usize, arena: &Vec<u8>) -> Self {
        Self {
            route,
            requested,
            arena: arena.len(),
            capacity: arena.capacity(),
            counts: [(0, 0); 5],
            slowest: None,
        }
    }

    pub(super) fn start<B, T>(&mut self, op: &Op<B, T>, index: usize) -> Sample {
        let (slot, kind, site, bytes, offset) = match op {
            Op::Buf {
                site, len, offset, ..
            } => (0, "buf", *site, *len, *offset),
            // Shared bytes are outside the arena, like an owned buffer.
            #[cfg(feature = "scene-winner")]
            Op::Shared { site, data, offset, .. } => (1, "shared", *site, data.bytes().len(), *offset),
            Op::Own {
                site, data, offset, ..
            } => (1, "own", *site, data.len(), *offset),
            Op::Tex {
                site, len, meta, ..
            } => (2, "tex", *site, *len, meta.mip_level as u64),
            Op::OwnTex {
                site, data, meta, ..
            } => (3, "own_tex", *site, data.len(), meta.mip_level as u64),
            #[cfg(feature = "scene-winner")]
            Op::MoveIndices { site, .. } => (4, "indices", *site, 0, 0),
            Op::Staged { site, view, offset } => (4, "staged", *site, view.len(), *offset),
        };
        self.counts[slot].0 += 1;
        self.counts[slot].1 += bytes;
        Sample {
            site,
            kind,
            bytes,
            offset,
            index,
            start: Instant::now(),
            cycles: thread_cycles(),
        }
    }

    pub(super) fn finish(&mut self, sample: Sample) {
        let elapsed = sample.start.elapsed();
        if self
            .slowest
            .as_ref()
            .is_none_or(|(time, ..)| elapsed > *time)
        {
            self.slowest = Some((elapsed, thread_cycles().wrapping_sub(sample.cycles), sample));
        }
    }

    pub(super) fn report(self) {
        let Some((duration, cycles, slow)) = self.slowest else {
            return;
        };
        let bytes = self.counts.iter().map(|x| x.1).sum();
        let calls: usize = self.counts.iter().map(|x| x.0).sum();
        let detail = format!(
            "{} requested={} calls={calls} arena={}/{} buf,own,tex,own_tex,staged={:?} \
             max_us={} cycles={cycles} index={} {} bytes={} offset_or_mip={} at={}",
            self.route,
            self.requested,
            self.arena,
            self.capacity,
            self.counts,
            duration.as_micros(),
            slow.index,
            slow.kind,
            slow.bytes,
            slow.offset,
            slow.site,
        );
        drop(events::event("q_stats", &detail, bytes));
    }
}
