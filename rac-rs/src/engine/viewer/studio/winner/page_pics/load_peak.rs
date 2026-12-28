//! Bound the temporary RGBA pages held while the packed relief and
//! replacement texture chains are also live. The plan is already final:
//! in particular, a failed CRC never reassigns a later page's layer.
use super::{Data, Path, SIDE, place, say};
use super::super::{page_pack::Found, page_relief::Slots};
use rayon::prelude::*;

const BATCH: usize = 8;
const RESERVE_LIMIT: usize = 256 << 20;
type Job<'a> = (usize, Found<'a>, &'a String, usize, bool, Option<(usize, bool)>);

// Do any bank growth before decoding, when the full set of replacement
// images and relief has not yet been allocated. Do not grow the length
// or allocate unbounded space on the strength of the pack header alone.
fn prepare_banks(g: &mut Data, jobs: &[Job<'_>]) {
    for (bank, side) in SIDE.into_iter().enumerate() {
        let added = jobs.iter().filter(|j| j.3 == bank && j.4).count();
        let stride = (0..8usize).map(|k| 4 * (side >> k).pow(2)).sum::<usize>();
        if let Some(bytes) = added.checked_mul(stride).filter(|n| (1..=RESERVE_LIMIT).contains(n))
            && let Some(data) = g.get_mut(&format!("bank{bank}"))
        {
            // A failed hint leaves place()'s ordinary growth unchanged.
            let _ = data.try_reserve_exact(bytes);
        }
    }
}

pub(super) fn fill(dir: &Path, g: &mut Data, slots: &mut Slots, mut jobs: Vec<Job<'_>>) {
    prepare_banks(g, &jobs);
    let mut rooms = slots.rooms(&jobs.iter().map(|j| j.5.is_some_and(|s| s.1)).collect::<Vec<_>>());
    // Each job owns exactly the slices it had in the all-at-once plan.
    // Drain in page order, dropping this window before decoding the next.
    for (batch, targets) in jobs.chunks_mut(BATCH).zip(rooms.chunks_mut(BATCH)) {
        let made: Vec<_> = batch.par_iter().zip(targets.par_iter_mut()).map(|(job, target)| {
            let side = SIDE[job.3];
            match target.take() {
                Some((paint, relief)) => job.1.whole(side, paint, relief),
                None => job.1.colour(side),
            }
        }).collect();
        for ((page, f, name, to, new, slot), picture) in batch.iter_mut().zip(made) {
            if picture.and_then(|p| place(g, *page, *to, &p, *new)).is_none() {
                *slot = None;
                eprintln!("winner: picture {name}: its pack is damaged, the old one stays");
                continue;
            }
            say(dir, name.as_str(), Some(&format!("page {page} of {}, {} x {}", SIDE[*to], f.row.wide, f.row.high)));
        }
    }
    drop(rooms);
    // The row table is independent of bank placement. Use the existing
    // jobs as success flags until the mutable atlas slices are released.
    for (page, f, name, _, _, slot) in jobs {
        if let Some((layer, _)) = slot {
            slots.row(name, page, layer, f.row.holes || f.row.from[2].size == 0);
        }
    }
}
