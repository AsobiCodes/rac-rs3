//! Water batches whose texture the game replaced under an unchanged TEX0 word inside one field. gsfull::texreq holds ONE picture per
//! TEX0 word (the one its first draw of a field reads). R&C3 gives the textures of each program-10 object the same VRAM blocks: on
//! level 35 the floor's green dots and, after them, the floor's tint layer both draw with TEX0 0x8006204599307106, and the PS2 samples
//! another picture for the tint (white, where the dots' picture is green) [C: run l35px5g, RAC_GSPIX 217,412; run l35td1]. The tint
//! layer drew with the dots' picture, so the floor missed its tint.
//! Here a batch whose texture (or palette) blocks got an upload in its own field carries that upload's identity (`WaterBatch::up`,
//! `water::GifRegs::up_of`) and a number per identity (`ordinal`, 1..); its picture is read at the batch's own place in the stream
//! (`take_at`, an overlay texture mark) and the pack asks for it by (TEX0, number) (`taken`). A batch without an upload in its field
//! keeps number 0 = texreq.
//! Off unless a pack switches it on (`set_on`): then every batch keeps number 0 (R&C2).

use super::gs::Gs;
use super::water::WaterBatch;
use crate::level::Texture;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// The texture-mark "program" of a take (overlay.rs `mark`): no VU1 program id (0..15) and none of texreq's own (0xfe, 0xff).
pub(super) const TAKE: u8 = 0xfd;
/// Numbers per word and field; further identities share the last.
const MAX: u8 = 7;

static ON: AtomicBool = AtomicBool::new(false);

/// One read picture: the upload identity it was read under and a version that changes with every new read.
struct Take {
    tex: Arc<Texture>,
    up: u64,
    ver: u32,
}
static TAKES: Mutex<Option<HashMap<(u64, u8), Take>>> = Mutex::new(None);

/// A pack asks for takes (its water reads `WaterBatch::take`).
pub fn set_on(on: bool) {
    ON.store(on, Relaxed);
}

pub(super) fn on() -> bool {
    ON.load(Relaxed)
}

/// The number of a batch of word `tex0` with upload identity `up` after the field's batches so far: 0 without an upload this field,
/// else the number of the earlier batch with the same identity, else the next free one (1.., capped).
pub(super) fn ordinal(before: &[WaterBatch], tex0: u64, up: u64) -> u8 {
    if up == 0 {
        return 0;
    }
    let mut top = 0;
    for b in before.iter().filter(|b| b.tex0 == tex0 && b.take != 0) {
        if b.up == up {
            return b.take;
        }
        top = top.max(b.take);
    }
    (top + 1).min(MAX)
}

/// Is the picture held for number `n` of this word not the one of identity `up` (a read is due)?
pub(super) fn due(tex0: u64, n: u8, up: u64) -> bool {
    TAKES.lock().is_ok_and(|t| t.as_ref().and_then(|m| m.get(&(tex0, n))).map_or(true, |x| x.up != up))
}

/// The mark of number `n` (overlay.rs `mark`: on the GS side, at the batch's place in the stream): the uploads so far are applied and
/// the picture is read as the batch's draw samples it.
pub(super) fn take_at(g: &mut Gs, tex0: u64, n: u8, up: u64) {
    if !due(tex0, n, up) {
        return;
    }
    g.flush_all();
    let vram = g.vram().as_ptr();
    // SAFETY: `vram` is the GS's whole local memory after `finish`, alive and unchanged during the read (as texreq's reads).
    let tex = Arc::new(unsafe { super::texreq::read(vram, tex0) });
    if super::texreq::texlog() {
        eprintln!("water take: {tex0:x} number {n} identity {up:x} read");
    }
    if let Ok(d) = std::env::var("RAC2_TEXDUMP") {
        let rgb = tex.rgba.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        let _ = std::fs::write(format!("{d}/tex_{tex0:016x}_t{n}.png"), crate::render::png(&crate::render::Image { w: tex.w, h: tex.h, rgb }));
        let rgb = tex.rgba.iter().flat_map(|p| [p[3], p[3], p[3]]).collect();
        let _ = std::fs::write(format!("{d}/alpha_{tex0:016x}_t{n}.png"), crate::render::png(&crate::render::Image { w: tex.w, h: tex.h, rgb }));
    }
    if let Ok(mut t) = TAKES.lock() {
        put(t.get_or_insert_with(HashMap::new), tex0, n, tex, up);
    }
}

fn put(m: &mut HashMap<(u64, u8), Take>, tex0: u64, n: u8, tex: Arc<Texture>, up: u64) {
    let ver = m.get(&(tex0, n)).map_or(1, |x| x.ver.wrapping_add(1).max(1));
    m.insert((tex0, n), Take { tex, up, ver });
}

/// The picture of number `n` (1..) of a TEX0 word and its version (it changes when the game uploads another picture for that number).
pub fn taken(tex0: u64, n: u8) -> Option<(Arc<Texture>, u32)> {
    TAKES.lock().ok()?.as_ref()?.get(&(tex0, n)).map(|x| (x.tex.clone(), x.ver))
}

/// A new level: the old level's pictures leave.
pub fn reset() {
    if let Ok(mut t) = TAKES.lock() {
        *t = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch(tex0: u64, up: u64, take: u8) -> WaterBatch {
        WaterBatch { tex0, up, take, ..Default::default() }
    }

    /// The level 35 floor: six dot batches under one upload, then the tint layer under the next one, then another word.
    #[test]
    fn a_new_upload_under_a_kept_word_gets_its_own_number() {
        let mut list: Vec<WaterBatch> = Vec::new();
        for (tex0, up) in [(7, 0xa1), (7, 0xa1), (7, 0xb2), (9, 0xc3), (7, 0xa1), (7, 0xb2), (7, 0), (7, 0xd4)] {
            let take = ordinal(&list, tex0, up);
            list.push(batch(tex0, up, take));
        }
        assert_eq!(list.iter().map(|b| b.take).collect::<Vec<_>>(), [1, 1, 2, 1, 1, 2, 0, 3]);
        // More identities than numbers share the last one.
        let many: Vec<WaterBatch> = (1..=MAX).map(|k| batch(7, 0x100 + k as u64, k)).collect();
        assert_eq!(ordinal(&many, 7, 0x999), MAX);
    }

    /// A number's picture is replaced (and its version moves) when its identity changes; the same identity is not read again.
    #[test]
    fn a_number_follows_its_identity() {
        let mut m = HashMap::new();
        let tex = || Arc::new(Texture { w: 1, h: 1, rgba: vec![[1, 2, 3, 4]] });
        put(&mut m, 7, 1, tex(), 0xa1);
        let v1 = m[&(7, 1)].ver;
        put(&mut m, 7, 1, tex(), 0xb2);
        assert!(m[&(7, 1)].ver != v1 && m[&(7, 1)].up == 0xb2 && !m.contains_key(&(7, 2)));
    }
}
