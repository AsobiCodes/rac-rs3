//! BLAS ownership is independent of the offsets of the source buffers.
//! Match against the last committed ranges before any growth can retire
//! a candidate. No hash, owner tag or transform is a proof of geometry.
use super::{Block, Chunks, Span, MAX};

type Geometry<'a> = (&'a [[f32; 3]], &'a [[u32; 3]]);
const MIN_FACES: usize = 1024;
const NONE: usize = usize::MAX;

// Prove both inputs reference only their own vertex span. Comparing
// relative indices in order preserves primitive numbering and winding.
fn same(old: &Span, new: &Span, before: Geometry<'_>, now: Geometry<'_>) -> bool {
    if old.points.len() != new.points.len() || old.faces.len() != new.faces.len() {
        return false;
    }
    let Some(p) = before.0.get(old.points.clone()) else { return false };
    let Some(t) = before.1.get(old.faces.clone()) else { return false };
    let q = &now.0[new.points.clone()];
    let u = &now.1[new.faces.clone()];
    if p.is_empty() || [0, p.len()/2, p.len()-1].into_iter()
        .any(|i| p[i].map(f32::to_bits) != q[i].map(f32::to_bits))
    {
        return false;
    }
    if bytemuck::cast_slice::<_,u8>(p) != bytemuck::cast_slice::<_,u8>(q) {
        return false;
    }
    let start = old.points.start as u32;
    let base = new.points.start as u32;
    let n = p.len() as u32;
    t.as_flattened().iter().zip(u.as_flattened()).all(|(&a, &b)| {
        let local = a.wrapping_sub(start);
        local < n && b.wrapping_sub(base) == local
    })
}

// Clean slots must keep their original owners. A retired slot may donate
// a BLAS in this frame, but only if it was live in the submitted frame.
fn dirty(c: &Chunks, i: usize, masks: Option<(u64, u64)>, before: Geometry<'_>, now: Geometry<'_>) -> bool {
    if let Some((v,t)) = masks { return (v | t) & (1u64 << i) != 0; }
    let new = &c.spans[i];
    if c.blocks.get(i).is_none_or(|b| b.span.points != new.points || b.span.faces != new.faces) {
        return true;
    }
    // Same-size swaps may leave both offsets unchanged. Sampling can
    // nominate dirty slots, never certify reuse or suppress an upload.
    let start = new.points.start;
    new.faces.len() >= MIN_FACES && !new.points.is_empty()
        && [start, start + new.points.len()/2, new.points.end-1].into_iter().any(|k|
            before.0.get(k).is_some_and(|p| p.map(f32::to_bits) != now.0[k].map(f32::to_bits)))
}

pub(super) fn assign(c: &mut Chunks, masks: Option<(u64,u64)>, before: Geometry<'_>, now: Geometry<'_>) -> (u64, bool) {
    #[cfg(windows)]
    if c.refit.is_some() { return (0, false); }
    let count = c.spans.len();
    if c.live == 0 || c.live > c.blocks.len() || c.blocks.len() > MAX || count > MAX {
        return (0, false);
    }
    let mut owner = [NONE; MAX];
    let mut taken = [false; MAX];
    for i in 0..count {
        if !dirty(c, i, masks, before, now) {
            if i >= c.live { return (0, false); }
            owner[i] = i;
            taken[i] = true;
        }
    }

    let mut reused = 0u64;
    let mut displaced = false;
    for (i, new) in c.spans.iter().enumerate() {
        if owner[i] != NONE || new.faces.len() < MIN_FACES { continue; }
        // Try the same slot first, then all other prior live slots.
        let candidate = std::iter::once(i).filter(|&j| j < c.live)
            .chain((0..c.live).filter(|&j| j != i))
            .find(|&j| !taken[j] && c.blocks[j].capacity >= new.faces.len()
                && same(&c.blocks[j].span, new, before, now));
        if let Some(j) = candidate {
            owner[i] = j;
            taken[j] = true;
            reused |= 1u64 << i;
            displaced |= i != j;
        }
    }
    // Even when every animated body changed, a new large arrival may
    // fit a recently vacated allocation. Only disturb dirty destinations,
    // keeping all certified offsets and early upload masks valid.
    if c.stable && !displaced {
        displaced=c.spans.iter().enumerate().any(|(i,s)| {
            owner[i]==NONE && c.blocks.get(i).is_none_or(|b| b.capacity<s.faces.len())
                && c.blocks.iter().enumerate().any(|(j,b)| !taken[j] && b.capacity>=s.faces.len())
        });
    }
    if displaced { relocate(c, owner, taken); }
    (reused, displaced)
}

// Assign unmatched ranges an unused allocation. Never duplicate a BLAS:
// a later build may mutate it in place. Prefer the original owner when
// it fits, then the smallest spare capable of this build.
fn relocate(c: &mut Chunks, mut owner: [usize; MAX], mut taken: [bool; MAX]) {
    let count = c.spans.len();
    for (i, span) in c.spans.iter().enumerate() {
        if owner[i] != NONE { continue; }
        let fits = |j: usize| !taken[j] && c.blocks[j].capacity >= span.faces.len();
        let spare = if c.stable {
            // Reserve larger allocations for later arrivals. Equal
            // capacity stays in the destination where possible.
            (0..c.blocks.len()).filter(|&j| fits(j))
                .min_by_key(|&j| (c.blocks[j].capacity,j!=i))
        } else if i < c.blocks.len() && fits(i) {
            Some(i)
        } else {
            (0..c.blocks.len()).filter(|&j| fits(j)).min_by_key(|&j| c.blocks[j].capacity)
        };
        if let Some(j) = spare {
            owner[i] = j;
            taken[j] = true;
        }
    }

    let mut pool: Vec<Option<Block>> = c.blocks.drain(..).map(Some).collect();
    for (i, &j) in owner[..count].iter().enumerate() {
        if j == NONE {
            let span = c.spans[i].clone();
            c.block(i, &span);
            continue;
        }
        let mut b = pool[j].take().unwrap();
        if i != j {
            // The input bytes still belong to the destination slot. Its
            // staged dirty bit remains set. Without staging, invalidate the
            // comparison ranges so the normal writer refreshes both streams.
            b.span = Span::default();
            #[cfg(feature="scene-winner")]
            b.extent.clear();
        }
        c.blocks.push(b);
    }
    // Only keep the old high-water count. Excess undersized allocations
    // are retired exactly as during ordinary capacity growth.
    let spare = pool.len().saturating_sub(count);
    c.blocks.extend(pool.into_iter().flatten().take(spare));
}
