//! Record the exact palette dependencies of each dispatch group at upload.
//! One run covers consecutive tiles with the same set of joints.
use super::{JOINTS, MobyClass};

type Mask = [u64; JOINTS / 64];
type Matrix = [f32; 12];

fn mark(mask: &mut Mask, joint: usize) {
    mask[joint / 64] |= 1u64 << (joint % 64);
}

fn intersects(a: Mask, b: Mask) -> bool {
    ((a[0] & b[0]) | (a[1] & b[1]) | (a[2] & b[2]) | (a[3] & b[3])) != 0
}

struct Run {
    used: Mask,
    first: u32,
    end: u32,
}

pub(super) struct Dependencies {
    runs: Vec<Run>,
    used: Mask,
    count: u32,
}

impl Dependencies {
    pub(super) fn new(class: &MobyClass) -> Self {
        let mut runs: Vec<Run> = Vec::new();
        let mut used = [0; 4];
        for (i, tile) in class.skin.chunks(64).enumerate() {
            let mut mask = [0; 4];
            for v in tile {
                for k in 0..3 {
                    // Ignore only +0 and -0. Subnormals are dependencies
                    // even if the device happens to flush them to zero.
                    if v.weights[k].to_bits() & 0x7fff_ffff != 0 {
                        mark(&mut mask, v.joints[k] as usize);
                    }
                }
            }
            if let Some(last) = runs.last_mut() && last.used == mask {
                last.end += 1;
                continue;
            }
            for i in 0..4 { used[i] |= mask[i]; }
            runs.push(Run { used: mask, first: i as u32, end: i as u32 + 1 });
        }
        Self { runs, used, count: class.skin.len().div_ceil(64) as u32 }
    }

    // No remap on the common all-dirty case. For partial updates publish
    // tile indices in ascending order, four per vec4. A zero return leaves
    // the whole prior output untouched.
    pub(super) fn select(&self, before: Option<&[Matrix]>, now: &[Matrix],
        rows: &mut Vec<[u32; 4]>) -> u32 {
        let Some(old) = before.filter(|old| old.len() == now.len()) else { return self.count };
        let mut changed = [0; 4];
        for (j, (a, b)) in old.iter().zip(now).enumerate() {
            if bytemuck::bytes_of(a) != bytemuck::bytes_of(b) {
                mark(&mut changed, j);
            }
        }
        if !intersects(changed, self.used) { return 0; }
        if self.used.iter().zip(changed).all(|(&used, delta)| used & !delta == 0) {
            return self.count;
        }
        let dirty = self.runs.iter().filter(|r| intersects(changed, r.used));
        let count = dirty.clone().map(|r| r.end - r.first).sum::<u32>();
        // Scattered remaps cost more than a few extra complete tiles.
        if count * 8 >= self.count * 7 { return self.count; }
        let mut slot = [0; 4];
        let mut lane = 0;
        for r in dirty {
            for tile in r.first..r.end {
                slot[lane] = tile;
                lane += 1;
                if lane == 4 {
                    rows.push(slot);
                    lane = 0;
                }
            }
        }
        if lane != 0 { rows.push(slot); }
        count
    }
}
