//! [P88 MEMORY] Large pictures on their way to the card (no retail counterpart).
//! `texture` = wgpu's `create_texture_with_data`, but handed over in pieces: without a submit in between, the upload buffers of a whole level
//! pile up to the size of its pictures again (Veldin 2.4 GB, on many cards in the card's own memory; a 6 GB card ran out there).
//! `step`: how many of the largest mips the three page banks go without, for cards the level does not fit on. 0 = everything (nothing changes).
use std::sync::atomic::{AtomicU32, Ordering};
use wgpu::*;

const PIECE: usize = 64 << 20;

/// The program's own wait for the card (it outlives a lost device; the engine's `gpu_lost::poll`), set once the device is made.
type Poll = fn(&Device, PollType) -> Result<PollStatus, PollError>;
static POLL: std::sync::OnceLock<Poll> = std::sync::OnceLock::new();
pub fn set_poll(f: Poll) {
    let _ = POLL.set(f);
}
pub(crate) fn poll(d: &Device, how: PollType) -> Result<PollStatus, PollError> {
    POLL.get().map_or_else(|| d.poll(how.clone()), |f| f(d, how.clone()))
}

/// The largest step there is.
pub const STEPS: u32 = 4;
const SKIP: [[u32; 3]; STEPS as usize + 1] = [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 2], [0, 2, 2]];
static STEP: AtomicU32 = AtomicU32::new(0);

/// Before a renderer is made (one thread makes them).
pub fn set_step(step: u32) {
    STEP.store(step.min(STEPS), Ordering::Release);
}
pub fn step() -> u32 {
    STEP.load(Ordering::Acquire)
}
/// The mips bank `i` (128, 512, 1280) goes without at this step.
pub fn skipped(step: u32, bank: usize) -> u32 {
    SKIP[step.min(STEPS) as usize][bank]
}
/// What is left of a bank of `bytes` (eight mips from `width` down) at this step.
pub fn left(step: u32, bank: usize, bytes: usize) -> usize {
    let width = [128usize, 512, 1280][bank];
    let sum = |from: u32| (from..8).map(|k| (width >> k).pow(2)).sum::<usize>();
    bytes / sum(0) * sum(skipped(step, bank))
}

/// `desc` with its first `skip` mips left out; `data` holds all of them, in `order`.
pub fn texture(d: &Device, q: &Queue, desc: &TextureDescriptor, order: util::TextureDataOrder, data: &[u8], skip: u32) -> Texture {
    let solid = desc.dimension == TextureDimension::D3;
    let full = desc.size;
    let skip = skip.min(desc.mip_level_count - 1);
    let small = TextureDescriptor {
        size: Extent3d {
            width: (full.width >> skip).max(1),
            height: (full.height >> skip).max(1),
            depth_or_array_layers: if solid { (full.depth_or_array_layers >> skip).max(1) } else { full.depth_or_array_layers },
        },
        mip_level_count: desc.mip_level_count - skip,
        usage: desc.usage | TextureUsages::COPY_DST,
        ..desc.clone()
    };
    let tex = d.create_texture(&small);
    let texel = desc.format.block_copy_size(None).expect("a colour format") as usize;
    let mut sent = 0usize;
    let mut flush = |more: usize, end: bool| {
        sent += more;
        if sent >= PIECE || end && sent > 0 {
            let at = q.submit(None::<CommandBuffer>);
            let _ = poll(d, PollType::Wait { submission_index: Some(at), timeout: None });
            sent = 0;
        }
    };
    // `planes` pictures of one mip from `z` on.
    let put = |mip: u32, z: u32, planes: u32, bytes: &[u8]| {
        let (w, h) = ((full.width >> mip).max(1), (full.height >> mip).max(1));
        q.write_texture(
            TexelCopyTextureInfo { texture: &tex, mip_level: mip - skip, origin: Origin3d { x: 0, y: 0, z }, aspect: TextureAspect::All },
            bytes,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * texel as u32), rows_per_image: Some(h) },
            Extent3d { width: w, height: h, depth_or_array_layers: planes },
        );
    };
    let plane = |mip: u32| (full.width >> mip).max(1) as usize * (full.height >> mip).max(1) as usize * texel;
    let mut at = 0usize;
    if !solid && matches!(order, util::TextureDataOrder::LayerMajor) {
        for layer in 0..full.depth_or_array_layers {
            for mip in 0..desc.mip_level_count {
                let n = plane(mip);
                if mip >= skip {
                    put(mip, layer, 1, &data[at..at + n]);
                    flush(n, false);
                }
                at += n;
            }
        }
    } else {
        for mip in 0..desc.mip_level_count {
            let (n, planes) = (plane(mip), if solid { (full.depth_or_array_layers >> mip).max(1) } else { full.depth_or_array_layers });
            if mip >= skip {
                let many = (PIECE / 4 / n).clamp(1, planes as usize) as u32;
                let mut z = 0;
                while z < planes {
                    let now = many.min(planes - z);
                    let from = at + z as usize * n;
                    put(mip, z, now, &data[from..from + now as usize * n]);
                    flush(now as usize * n, false);
                    z += now;
                }
            }
            at += n * planes as usize;
        }
    }
    flush(0, true);
    tex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_size_bank_keeps_a_quarter() {
        let layer = |w: usize| (0..8).map(|k| 4 * (w >> k).pow(2)).sum::<usize>();
        let big = 10 * layer(1280);
        assert_eq!(left(0, 2, big), big);
        assert_eq!(left(1, 2, big), big - 10 * 4 * 1280 * 1280);
        assert_eq!(left(1, 1, 3 * layer(512)), 3 * layer(512));
        assert_eq!(left(4, 0, 5 * layer(128)), 5 * layer(128));
    }
}
