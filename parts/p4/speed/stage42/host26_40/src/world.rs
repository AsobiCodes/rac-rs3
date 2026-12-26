//! Opt-in world response. All adaptation happens on the renderer's private copy.
//! The default path uses the original shaders and packet layout.
use super::{Data, SceneInputs};
mod slats;
mod fixtures;
pub(super) use fixtures::adapt as fixture_shader;
pub(super) use slats::adapt as slat_shader;
const KEY: &str = "world_response_35";
const STRIDE: u32 = 65536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum WorldFinish {
    SmoothPaint = 1,
    Recess = 2,
    Edge = 3,
    Reflector = 4,
    Inlay = 5,
    Slatted = 6,
}

fn uint(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn float(b: &[u8], at: usize) -> f32 {
    f32::from_bits(uint(b, at))
}

impl SceneInputs {
    /// Before Renderer::new or either shared constructor. Idempotent.
    pub fn enable_world_response(&mut self) {
        self.geometry
            .entry(KEY.into())
            .or_insert_with(|| vec![0; 2048]);
    }
    /// Optional semantic material overrides on the signed world prefix only.
    /// Calling this without enable_world_response or on a rig suffix fails closed.
    pub fn set_world_finish(&mut self, slot: u32, finish: WorldFinish) -> bool {
        let Some(counts) = self.geometry.get("counts").filter(|c| c.len() >= 32) else {
            return false;
        };
        if slot >= uint(counts, 28).min(2048) {
            return false;
        }
        let Some(p) = self
            .geometry
            .get("pages")
            .and_then(|b| b.chunks_exact(32).nth(slot as usize))
        else {
            return false;
        };
        if !valid_row(p) {
            return false;
        }
        let Some(roles) = self.geometry.get_mut(KEY).filter(|r| r.len() == 2048) else {
            return false;
        };
        roles[slot as usize] = finish as u8;
        true
    }
}

fn valid_row(p: &[u8]) -> bool {
    let v = float(p, 28);
    (0.0..STRIDE as f32).contains(&v) && v.fract() == 0.
}

pub(super) fn take(data: &mut Data) -> Option<Vec<u8>> {
    data.remove(KEY).filter(|v| v.len() == 2048)
}

fn trim_roles(pages: &[u8], roles: &mut [u8]) {
    // All four class, mask and linear gain tuples must agree. Bank/layer
    // are storage addresses. Deduplication and higher resolution replacements
    // can change either address and the associated relief row independently.
    for (id, key) in include_bytes!("../trim.bin").chunks_exact(96).enumerate() {
        let role = match id {
            0 => WorldFinish::Edge,
            1 => WorldFinish::Reflector,
            2 => WorldFinish::Inlay,
            _ => continue,
        };
        for i in 0..(pages.len() / 32).saturating_sub(3) {
            let group = &pages[32 * i..32 * i + 128];
            if group
                .chunks_exact(32)
                .zip(key.chunks_exact(24))
                .all(|(p, k)| p[8..28] == k[..20] && valid_row(p))
            {
                for dst in &mut roles[i..i + 4] {
                    if *dst == 0 {
                        *dst = role as u8;
                    }
                }
            }
        }
    }
}

fn retain_lenses(data: &mut Data, n: usize) {
    // Simplifying the housing independently from the light behind it can seal
    // the aperture. Keep the pair together while its projected size is large.
    let mut items = data.remove("instances").unwrap();
    let pages = &data["pages"];
    let lit: Vec<bool> = pages
        .chunks_exact(32)
        .take(n)
        .map(|p| float(p, 8) == 7.)
        .collect();
    let v = &data["vertices"];
    let ix = &data["indices"];
    let batches = &data["batches"];
    let mut lenses = vec![None; batches.len() / 16];
    for item in items.chunks_exact_mut(96) {
        if float(item, 88) < 2. {
            continue;
        }
        let batch = float(item, 60) as usize;
        let Some(flag) = lenses.get_mut(batch) else {
            continue;
        };
        let visible = flag.get_or_insert_with(|| {
            let b = &batches[batch * 16..];
            let start = uint(b, 0) as usize;
            let count = uint(b, 4) as usize + uint(b, 8) as usize;
            let Some(indices) = ix.get(4 * start..4 * (start + count)) else {
                return false;
            };
            indices.chunks_exact(12).any(|tri| {
                let p = uint(tri, 0) as usize * 32;
                v.get(p..p + 32)
                    .is_some_and(|x| lit.get(float(x, 12) as usize) == Some(&true))
            })
        });
        if !*visible {
            continue;
        }
        let span = float(item, 64).max(float(item, 68)).max(float(item, 72));
        // At native 1440p half-width focal length 2048, ~128 px full span.
        let first = float(item, 80).max((32. * span).min(float(item, 76)));
        let second = float(item, 84).max(first);
        item[80..84].copy_from_slice(&first.to_le_bytes());
        item[84..88].copy_from_slice(&second.to_le_bytes());
    }
    data.insert("instances".into(), items);
}

pub(super) fn adapt(data: &mut Data, mut roles: Vec<u8>) {
    let n = (uint(&data["counts"], 28) as usize)
        .min(data["pages"].len() / 32)
        .min(roles.len());
    retain_lenses(data, n);
    let pages = &mut data.get_mut("pages").unwrap()[..32 * n];
    trim_roles(pages, &mut roles);
    // Exact integer in a float. World-only shader decodes before indexing.
    for (page, role) in pages.chunks_exact_mut(32).zip(roles) {
        if role != 0 && valid_row(page) {
            let encoded = float(page, 28) + ((role as u32) * STRIDE) as f32;
            page[28..32].copy_from_slice(&encoded.to_le_bytes());
        }
    }
}
