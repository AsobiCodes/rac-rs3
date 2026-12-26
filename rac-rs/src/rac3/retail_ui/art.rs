//! Source images only. No framebuffer, submission scan or retail overlay.
//! 07 41c830, 420850, 420920. The first bank is resident PSMT8H.
//! Its EE upload pointer has been recycled by the time a save is loaded.
use super::rd;
use crate::icons::Img;
use rac_engine::{
    gsfull::gs_mem,
    ui::instruments::{self, Mark},
};
use std::sync::{Arc, Mutex};

struct TerrainCache {
    indexed: Vec<u8>,
    palette: Box<[[u8; 4]; 256]>,
    rgba: Arc<Img>,
}
static MAP: Mutex<Option<TerrainCache>> = Mutex::new(None);

pub(super) fn ptr(r: &[u8], a: u32) -> Option<u32> {
    rd(r, a).filter(|v| (0x100000..0x2000000).contains(v) && v & 3 == 0)
}
fn half(r: &[u8], a: u32) -> Option<u32> {
    Some(u16::from_le_bytes(r.get(a as usize..a as usize + 2)?.try_into().ok()?) as u32)
}
fn slice(r: &[u8], a: u32, len: u32) -> Option<&[u8]> {
    r.get(a as usize..a as usize + len as usize)
}
pub(super) fn lookup(r: &[u8], table: u32, id: u32, frame: u32) -> Option<u32> {
    let d = ptr(r, table)?;
    for i in 0..1024 {
        let row = d + i * 8;
        let key = half(r, row)?;
        if key == 0xffff {
            break;
        }
        if key == id {
            return (frame < half(r, row + 2)?).then_some(half(r, row + 4)? + frame);
        }
    }
    None
}
fn addresses(r: &[u8], table: u32, index: u32) -> Option<(u32, u32)> {
    if index >= 4096 {
        return None;
    }
    let pair = ptr(r, table + 4)? + 4 * index;
    let (p, t) = (half(r, pair)?, half(r, pair + 2)?);
    if p >= 4096 || t >= 4096 {
        return None;
    }
    Some((
        ptr(r, ptr(r, table + 12)? + 8 * p)?,
        ptr(r, table + 8)? + 8 * t,
    ))
}
fn palette(r: &[u8], p: u32) -> Option<Box<[[u8; 4]; 256]>> {
    let data = slice(r, p, 1024)?;
    Some(Box::new(std::array::from_fn(|i| {
        let j = 4 * ((i & 0xe7) | ((i & 8) << 1) | ((i & 16) >> 1));
        std::array::from_fn(|k| data[j + k].saturating_mul(2))
    })))
}
struct Resident {
    block: u32,
    palette: Box<[[u8; 4]; 256]>,
    dims: [u32; 2],
    angle: f32,
}
#[derive(Default)]
pub(super) struct Images {
    pending: Vec<(u32, Resident)>,
    ready: Vec<(u32, Arc<Img>)>,
}
// A radio speaker texture is queued by the item TEX0 getter. The transient
// GS page can already hold another texture by the time the GS field ends.
// Resolve the matching 64-square PSMT8 entry and its own CLUT on submission.
pub(super) fn radio(r: &[u8], ra: u32, tex: u64) -> Option<Arc<Img>> {
    let jal = rd(r,ra.checked_sub(0x48)?)?;
    if jal >> 26 != 3 || tex == 0 { return None; }
    let get = (jal & 0x03ff_ffff) << 2;
    if !(0x100000..0x1fff000).contains(&get) || rd(r,get+4)? != 0x0080582d
        || rd(r,get+0x40c)? != 0x000b2100 || rd(r,get+0x418)? != 0xdd430000
        || rd(r,get+0x4f0)? != 0x9544000a || rd(r,get+0x504)? != 0x95430008 {
        return None;
    }
    let addr = |hi: u32,lo: u32| -> Option<u32> { Some((rd(r,get+hi)? << 16).wrapping_add_signed(rd(r,get+lo)? as i16 as i32)) };
    let table = addr(0x408,0x410)?;
    let base = ptr(r,addr(0x4f4,0x4f8)?)?;
    if !(0x100000..0x1fff000).contains(&table) { return None; }
    let row = (0..256).map(|i| table+i*16).find(|&at|
        rd(r,at) == Some(tex as u32) && rd(r,at+4) == Some((tex>>32) as u32)
        && rd(r,at+12) == Some(0x00130606))?;
    let pal = palette(r, base.checked_add(64*half(r,row+10)?)?)?;
    let data = slice(r,base.checked_add(64*half(r,row+8)?)?,4096)?;
    Some(decoded(64,64,0.,data.iter().flat_map(|&i| pal[i as usize]).collect()))
}

fn decoded(w: u32, h: u32, angle: f32, pixels: Vec<u8>) -> Arc<Img> {
    Arc::new(if angle == 0. {
        (w, h, pixels)
    } else {
        instruments::turn(&pixels, w, h, angle)
    })
}
/// [FPS7] The icons of the last fields: the game's HUD draws the same few every field, and each was decoded (and turned) anew on the
/// thread that draws the 2D layer (3 ms of its 20 on the laptop). Only what is asked for again is compared, by every index and colour.
struct Kept {
    source: Resident,
    indices: Vec<u8>,
    image: Arc<Img>,
}
const KEPT_MAX: usize = 32;
static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

fn kept_image(kept: &mut Vec<Kept>, vram: &[u8], source: Resident) -> Arc<Img> {
    let [w, h] = source.dims;
    let lut = gs_mem::luts();
    let mut indices = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        indices.extend((0..w).map(|x| vram[gs_mem::a32(lut, source.block, (w / 64).max(1), x, y) + 3]));
    }
    if rac_engine::devtune::f32("ui_kept", 1.) >= 0.5
        && let Some(i) = kept.iter().position(|k| {
            k.source.block == source.block && k.source.dims == source.dims && k.source.angle.to_bits() == source.angle.to_bits()
                && k.source.palette == source.palette && k.indices == indices
        })
    {
        let k = kept.remove(i);
        let image = k.image.clone();
        kept.push(k); // the newest last
        return image;
    }
    let mut px = vec![0; indices.len() * 4];
    for (to, &i) in px.chunks_exact_mut(4).zip(&indices) {
        to.copy_from_slice(&source.palette[i as usize]);
    }
    let image = decoded(w, h, source.angle, px);
    if kept.len() >= KEPT_MAX {
        kept.remove(0);
    }
    kept.push(Kept { source, indices, image: image.clone() });
    image
}
impl Images {
    pub(super) fn source(&mut self, id:u32, img:Arc<Img>) { self.ready.push((id,img)); }
    pub fn pending(&self) -> bool {
        !self.pending.is_empty()
    }
    pub fn resolve(&mut self, vram: &[u8]) {
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        for (id, source) in self.pending.drain(..) {
            self.ready.push((id, kept_image(&mut kept, vram, source)));
        }
    }
    pub fn publish(&self) {
        if !self.ready.is_empty() {
            crate::icons::put_models(
                self.ready
                    .iter()
                    .map(|(id, img)| (*id, (**img).clone()))
                    .collect(),
            );
        }
    }
    pub fn ready(&self, id: u32) -> bool {
        self.ready.iter().any(|(i, _)| *i == id)
    }
    pub fn add(&mut self, r: &[u8], table: u32, index: u32, id: u32, m: &mut Mark) -> Option<()> {
        let (p, t) = addresses(r, table, index)?;
        let header = rd(r, t + 4)?;
        let block = header & 65535;
        let (tw, th) = ((header >> 16) & 255, header >> 24);
        if !(2..=8).contains(&tw) || !(2..=8).contains(&th) {
            return None;
        }
        let (w, h) = (1u32 << tw, 1u32 << th);
        if !self.ready(id) && !self.pending.iter().any(|(n, _)| *n == id) {
            let pal = palette(r, p)?;
            let limit = rd(r, 0x1a1ed4)? >> 8;
            if block != 0 && block < limit {
                if limit > 0x4000 || block + ((w.max(8) * h.max(8) * 4).div_ceil(256)) > limit {
                    return None;
                }
                self.pending.push((
                    id,
                    Resident {
                        block,
                        palette: pal,
                        dims: [w, h],
                        angle: m.angle,
                    },
                ));
            } else {
                let b = slice(r, ptr(r, t)?, w * h)?;
                let px = b.iter().flat_map(|&i| pal[i as usize]).collect();
                self.ready.push((id, decoded(w, h, m.angle, px)));
            }
        }
        if m.angle != 0. {
            let side = (w as f32).hypot(h as f32).ceil();
            for (i, d) in [w, h].into_iter().enumerate() {
                let old = m.rect[i + 2];
                m.rect[i + 2] *= side / d as f32;
                m.rect[i] += (old - m.rect[i + 2]) / 2.;
            }
        }
        m.image = Some(id);
        Some(())
    }
    // 48e67c, 48e6c8/72c, 48e7dc: PAL has applied its exploration bitset
    // to the indexed destination before uploading the 512 by 512 image.
    pub fn terrain(&mut self, r: &[u8], table: u32, level: u32, m: u32, id: u32) -> Option<()> {
        let index = lookup(r, table, 0xe999, level)?;
        let (p, _) = addresses(r, table, index)?;
        let pal = palette(r, p)?;
        let stream = ptr(r, m + 0x428)?;
        let off = rd(r, stream + 12)?;
        let addr = stream.checked_add(off)?;
        let bytes = slice(r, addr, 512 * 512)?;
        if self.ready(id) {
            return Some(());
        }
        // Cache source art only. Even on the same planet a new exploration
        // bit or palette entry invalidates the image. Never cache transforms.
        let mut slot = MAP.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = slot
            .as_ref()
            .filter(|v| v.indexed == bytes && v.palette == pal)
        {
            self.ready.push((id, hit.rgba.clone()));
            return Some(());
        }
        let px = bytes.iter().flat_map(|&i| pal[i as usize]).collect();
        let rgba = Arc::new((512, 512, px));
        *slot = Some(TerrainCache {
            indexed: bytes.to_vec(),
            palette: pal,
            rgba: rgba.clone(),
        });
        self.ready.push((id, rgba));
        Some(())
    }
}
