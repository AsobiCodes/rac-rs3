//! Compare settled offsets independently for the picture and hair-free rays.
//! Only a complete slot with the same stamp at the same address can stay.
use super::{Crowd, Laid, Times, backend, views};
use std::ops::Range;

type Entry<'a> = (&'a [u32], &'a [u32]);

struct Run {
    slots: Range<usize>,
    first: usize,
    end: usize,
    zeros: usize,
}

impl Run {
    fn len(&self) -> usize { self.end - self.first + self.zeros }

    fn fill(&self, dst: wgpu::WriteOnly<'_, [u8]>, entries: &[Entry<'_>], rays: bool) {
        let group = &entries[self.slots.clone()];
        if rays {
            views::ray_list(dst, group.iter().copied(), self.end - self.first);
        } else {
            views::picture(dst, group.iter().map(|e| e.0));
        }
    }
}

// Bridge short clean gaps rather than paying for another queue operation.
// Bound fragmentation even for alternating tiny slots.
const GAP: usize = 4096;
const MAX_RUNS: usize = 16;

fn changed(old: &[Laid], next: &[Laid], keep: usize, rays: bool, before: usize) -> Vec<Run> {
    let end = |v: &Laid| if rays { v.rays } else { v.end };
    let mut runs = Vec::<Run>::new();
    let mut cursor = keep;
    let mut first = next[..keep].last().map_or(0, end);
    for (i, row) in next.iter().enumerate().skip(keep) {
        let limit = end(row);
        if limit == first { continue; }
        while cursor < old.len() && end(&old[cursor]) < limit { cursor += 1; }
        let same = old.get(cursor).is_some_and(|p| {
            end(p) == limit && p.slot == row.slot && p.stamp == row.stamp
                && old[..cursor].last().map_or(0, end) == first
        });
        if !same {
            let full = runs.len() >= MAX_RUNS;
            if let Some(last) = runs.last_mut().filter(|r| full || first - r.end <= GAP) {
                last.end = limit;
                last.slots.end = i + 1;
            } else {
                runs.push(Run { slots: i..i + 1, first, end: limit, zeros: 0 });
            }
        }
        first = limit;
    }
    if rays && before > first {
        if let Some(last) = runs.last_mut().filter(|r| r.end == first) {
            last.zeros = before - first;
        } else {
            runs.push(Run { slots: 0..0, first, end: first, zeros: before - first });
        }
    }
    runs
}

impl Crowd {
    pub(super) fn write_runs(
        &mut self, q: &wgpu::Queue, r: &backend::Renderer, times: Times, before: usize, keep: usize,
    ) -> Option<()> {
        let picture = times.span("cast_picture");
        let mut next = Vec::with_capacity(self.live.len());
        let mut entries = Vec::with_capacity(self.live.len());
        let (mut end, mut rays) = (0, 0);
        for &slot in &self.live {
            let e = &self.slots[&slot];
            end += e.indices.len();
            if r.ray_indices.is_some() {
                rays += e.indices.len().checked_sub(3 * e.hair.len())?;
            }
            next.push(Laid { slot, stamp: e.stamp, end, rays });
            entries.push((e.indices.as_slice(), e.hair.as_slice()));
        }
        let visible = changed(&self.laid, &next, keep, false, 0);
        let shadow = if r.ray_indices.is_some() {
            changed(&self.laid, &next, keep, true, before)
        } else { Vec::new() };
        drop(picture);
        let base = self.base_i as usize;
        let skin = r.skin_indices.as_ref()?;
        if let ([a], [b], Some(list)) = (&visible[..], &shadow[..], &r.ray_indices)
            && a.len().min(b.len()) >= 262144 && crate::viewer::bgpool::local_frame_threads() >= 2
        {
            // Both are large contiguous rewrites. Only fill the two disjoint
            // staging views in parallel. Queue access and drops stay ordered
            // on the render thread, including when a partial write fails.
            let queue = times.span("cast_queue");
            let mut va = q.write_buffer_with(skin, ((base + a.first) * 4) as u64, ((a.len() * 4) as u64).try_into().ok()?)?;
            let mut vb = q.write_buffer_with(list, ((base + b.first) * 4) as u64, ((b.len() * 4) as u64).try_into().ok()?)?;
            drop(queue);
            let pair = times.span("cast_pair");
            rayon::join(
                || a.fill(va.slice(..), &entries, false),
                || b.fill(vb.slice(..), &entries, true),
            );
            drop(pair);
            let _queue = times.span("cast_queue");
            drop(va);
            drop(vb);
        } else {
            for (runs, buffer, is_ray) in [(&visible, Some(skin), false), (&shadow, r.ray_indices.as_ref(), true)] {
                for run in runs {
                    views::write(q, buffer?, base + run.first, run.len(), times, |dst| {
                        let _span = times.span(if is_ray { "cast_rays" } else { "cast_picture" });
                        run.fill(dst, &entries, is_ray);
                    })?;
                }
            }
        }
        // On any failure the old prefix is still available for the full
        // suffix fallback, which overwrites all partially enqueued writes.
        self.laid = next;
        Some(())
    }
}
