//! Load-time response adaptation. Only the renderer's private copy changes.
//! The caller can still address every page, joint, and vertex by its original index.
use super::Data;
const CHART: &[u8] = include_bytes!("../chart.bin");
const COATING: &[u8] = include_bytes!("../coating.bin");
const TRIM: &[u8] = include_bytes!("../trim.bin");
const FINISH: &[u8] = include_bytes!("../finish.bin");
const RESTORED: u32 = 1 << 30;

fn tag(data: &mut Data, slot: usize, bits: u32) {
    let i = 192 + 4 * slot;
    let word = &mut data.get_mut("style").unwrap()[i..i + 4];
    let prev = u32::from_le_bytes(word[..].try_into().unwrap());
    word.copy_from_slice(&(prev | bits).to_le_bytes());
}
fn word(p: &[u8], k: usize) -> f32 {
    f32::from_le_bytes(p[k * 4..k * 4 + 4].try_into().unwrap())
}
fn bind_chart(data: &mut Data, slot: usize) {
    let page = &data["pages"];
    if slot + 1 >= page.len() / 32 {
        return;
    }
    let mut offsets = [0usize; 2];
    let bank = &data["bank0"];
    for (j, swatch) in [[139u8, 150, 148, 255], [70, 85, 91, 255]]
        .iter()
        .enumerate()
    {
        let p = &page[(slot + j) * 32..][..32];
        if word(p, 0) != 0. || word(p, 2) != 2. || word(p, 3) != 0. {
            return;
        }
        let layer = word(p, 1) as usize;
        if layer >= bank.len() / COATING.len() {
            return;
        }
        let start = layer * COATING.len();
        if !bank[start..start + COATING.len()]
            .chunks_exact(4)
            .all(|c| c == swatch.as_slice())
        {
            return;
        }
        if page.chunks_exact(32).filter(|r| r[..8] == p[..8]).count() != 1 {
            return;
        }
        offsets[j] = start;
    }
    let vertices = &data["skin"];
    let Some(index) = vertices.chunks_exact(64).position(|v| {
        let id = word(v, 3);
        id == slot as f32 || id == (slot + 1) as f32
    }) else {
        return;
    };
    let range = index * 64..(index + CHART.len() / 20) * 64;
    let Some(block) = vertices.get(range.clone()) else {
        return;
    };
    if !block
        .chunks_exact(64)
        .zip(CHART.chunks_exact(20))
        .all(|(v, c)| {
            v[..12] == c[..12] && (word(v, 3) == slot as f32 || word(v, 3) == (slot + 1) as f32)
        })
    {
        return;
    }
    for (v, c) in data.get_mut("skin").unwrap()[range]
        .chunks_exact_mut(64)
        .zip(CHART.chunks_exact(20))
    {
        v[32..40].copy_from_slice(&c[12..20]);
    }
    for (j, off) in offsets.iter().copied().enumerate() {
        data.get_mut("bank0").unwrap()[off..off + COATING.len()].copy_from_slice(COATING);
        data.get_mut("pages").unwrap()[(slot + j) * 32 + 8..(slot + j) * 32 + 12]
            .copy_from_slice(&3f32.to_le_bytes());
        tag(data, slot + j, RESTORED);
    }
}
pub(super) fn adapt(data: &mut Data, actors: bool) {
    let n = (data["pages"].len() / 32).min(2048);
    // The packet count excludes the rig suffix. Some exported tables still have
    // a previous rig's entire style word in the middle of the static range.
    let world = u32::from_le_bytes(data["counts"][28..32].try_into().unwrap()) as usize;
    for slot in 0..n {
        let i = 192 + slot * 4;
        let w = u32::from_le_bytes(data["style"][i..i + 4].try_into().unwrap());
        if slot >= world {
            if actors && w == 1152 && slot + 1 < n {
                bind_chart(data, slot);
            }
            continue;
        }
        if matches!(w, 128 | 384 | 640 | 1152) {
            data.get_mut("style").unwrap()[i..i + 4].fill(0);
        }
        if slot + 4 > world.min(n) {
            continue;
        }
        let group = &data["pages"][slot * 32..(slot + 4) * 32];
        let recipe = TRIM.chunks_exact(96).position(|set| {
            group
                .chunks_exact(32)
                .zip(set.chunks_exact(24))
                .enumerate()
                .all(|(j, (p, key))| {
                    word(p, 0) == 0. && word(p, 1) == word(group, 1) + j as f32 && p[8..] == key[..]
                })
        });
        if let Some(id) = recipe {
            for j in 0..4 {
                let k = i + j * 4;
                let flags = u32::from_le_bytes(data["style"][k..k + 4].try_into().unwrap());
                if !matches!(flags, 0 | 128 | 384 | 640 | 1152) {
                    continue;
                }
                let bits = RESTORED | ((id as u32) << 27);
                data.get_mut("style").unwrap()[k..k + 4].copy_from_slice(&bits.to_le_bytes());
            }
        }
    }
}
pub(super) fn light_data(src: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(src.len() + FINISH.len() + 16);
    bytes.extend_from_slice(src);
    let at = 1038 * 16;
    // Signed pointers emitted by the earlier tools already refer to valid rows.
    for record in include_str!("../profiles.txt").lines() {
        let values: Vec<f32> = record
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        if &src[at..at + 16] == bytemuck::cast_slice::<f32, u8>(&values[..4]) {
            let ptr = -((bytes.len() / 16) as f32);
            bytes[at..at + 4].copy_from_slice(&ptr.to_le_bytes());
            bytes.extend_from_slice(bytemuck::cast_slice(&values[4..8]));
            break;
        }
    }
    bytes.extend_from_slice(FINISH);
    bytes
}

/// The optional rigid subdraw inherits the signed parent's joint. It has no new
/// host-side pages, pose rows or live-buffer reservations.
pub(super) fn attachment(data: &Data) -> Option<(Vec<u8>, &'static [u8], u32)> {
    let source = data.get("skin")?;
    let payload: &'static [u8] = include_bytes!("../attachment.bin");
    let read = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
    let (keys, nv, ni) = (read(payload), read(&payload[4..]), read(&payload[8..]));
    let (signature, body) = payload[12..].split_at(keys * 24);
    let (part, indices) = body.split_at(nv * 32);
    if indices.len() != ni * 4 {
        return None;
    }
    let first = source
        .chunks_exact(64)
        .position(|v| v[..12] == signature[4..16] && v[32..40] == signature[16..24])?;
    let mut end = first;
    let mut bind = None;
    for key in signature.chunks_exact(24) {
        let j = first + read(key);
        let v = source.get(j * 64..j * 64 + 64)?;
        if v[..12] != key[4..16] || v[32..40] != key[16..24] {
            return None;
        }
        bind = Some((word(v, 3), word(v, 13)));
        end = end.max(j + 1);
    }
    let (slot, joint) = bind?;
    if slot < 0. || slot >= 2048. || joint < 0. || joint >= read(&data["skin_count"][8..]) as f32 {
        return None;
    }
    let offset = 192 + slot as usize * 4;
    if read(&data["style"][offset..]) & 128 == 0 {
        return None;
    }
    if source
        .chunks_exact(64)
        .any(|v| v[..12] == part[..12] && v[32..40] == part[24..32])
    {
        return None;
    }
    let mut out = Vec::with_capacity(nv * 64);
    for v in part.chunks_exact(32) {
        out.extend_from_slice(&v[..12]);
        out.extend_from_slice(&slot.to_le_bytes());
        out.extend_from_slice(&v[12..24]);
        out.extend_from_slice(&0f32.to_le_bytes());
        out.extend_from_slice(&v[24..32]);
        out.extend_from_slice(bytemuck::cast_slice(&[1f32, 0., 0., joint, 0., 0.]));
    }
    Some((out, indices, end as u32))
}
