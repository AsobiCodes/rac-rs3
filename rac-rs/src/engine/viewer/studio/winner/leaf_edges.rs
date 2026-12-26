//! Some unmasked grass materials are transition tiles. One edge is soil
//! and the other is foliage. Classify just these axes once at load time,
//! after the original atlas and material metadata have been authenticated.
use super::backend::Data;

// The base mip is first in each layer of the three static colour banks.
fn edges(data: &Data, bank: usize, layer: usize) -> Option<u8> {
    let (name, width) = *[("bank0", 128usize), ("bank1", 512), ("bank2", 1280)].get(bank)?;
    let stride: usize = (0..8).map(|k| (width >> k).pow(2) * 4).sum();
    let start = layer.checked_mul(stride)?;
    let pixels = data.get(name)?.get(start..start.checked_add(4 * width * width)?)?;
    let green = |x: usize, y: usize| {
        let i = (y * width + x) * 4;
        let [r, g, b] = [pixels[i], pixels[i + 1], pixels[i + 2]].map(i32::from);
        i32::from(5 * g - 4 * b - r > 75)
    };
    let n = width / 64;
    let mut mismatch = [0; 2];
    for i in 0..width {
        let mut delta = [0i32; 2];
        for j in 0..n {
            let other = width - n + j;
            delta[0] += green(j, i) - green(other, i);
            delta[1] += green(i, j) - green(i, other);
        }
        mismatch[0] += delta[0].unsigned_abs() as usize;
        mismatch[1] += delta[1].unsigned_abs() as usize;
    }
    let [u, v] = mismatch.map(|value| u8::from(value * 5 > 2 * width * n));
    Some(u | v << 1)
}

pub(super) fn classify(data: &mut Data, lights: &[u8], original: usize) {
    let Some(pages) = data.get("pages") else { return };
    let mut changed = Vec::new();
    for (i, bytes) in pages.chunks_exact(32).take(original).enumerate() {
        let q: [f32; 8] = bytemuck::pod_read_unaligned(bytes);
        if q[2] != 18. || q[3] != 0. || !(1.0..65535.0).contains(&q[7]) {
            continue;
        }
        let offset = 16 * (1042 + 5 * q[7] as usize) + 8;
        if lights.get(offset..offset + 4) != Some(&13f32.to_le_bytes()[..]) { continue; }
        if let Some(axis @ 1..=3) = edges(data, q[0] as usize, q[1] as usize) {
            changed.push((32 * i + 12, -95.0 - f32::from(axis)));
        }
    }
    if let Some(table) = data.get_mut("pages") {
        for (i, mask) in changed {
            table[i..i+4].copy_from_slice(&mask.to_le_bytes());
        }
    }
}
