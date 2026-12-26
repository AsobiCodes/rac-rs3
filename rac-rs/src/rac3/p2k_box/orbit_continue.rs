//! C211 conditional Continue, on the retail
//! world dialog route only. Keep the existing hit-test and input guard.
use super::{Facts, bytes, lock};
use crate::{orbit_passage, pause_root::rd};
use rac_engine::ui::{
    orbit::passage,
    prim::{Prim, Rect},
};
use std::sync::Mutex;

const BODY: u32 = 0x1fff8f0;
const BUTTON: u32 = 0x1fff8c0;
const N: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Continue,
    Localized,
}
#[derive(Clone)]
struct Frame {
    pic: u64,
    msg: u32,
    facts: Facts,
    slots: [Option<u32>; 2],
    tag: Option<(Kind, u32, u32)>,
}
static FRAMES: Mutex<[Option<Frame>; N]> = Mutex::new([const { None }; N]);

fn classify(body: u32, caption: u32) -> Option<Kind> {
    match (body, caption) {
        // [I] Game Over with Cross Continue. Neither string alone opens it.
        (0x11f5, 0x8de) => Some(Kind::Continue),
        _ => None,
    }
}

fn read(ram: &[u8]) -> Option<(Facts, (Kind, u32, u32))> {
    if orbit_passage::dialog(ram)? != 1 {
        return None;
    }
    let body = rd(ram, BODY)?;
    let caption = rd(ram, BUTTON)?;
    let (bank, n) = orbit_passage::bank(ram)?;
    let table = ram.get(bank as usize..(bank + 16 * n) as usize)?;
    let original = crate::kbm_prompts::prompt_original(ram, caption);
    let mut ids = [None, None];
    for row in table.chunks_exact(16) {
        let ptr = u32::from_le_bytes(row[..4].try_into().ok()?);
        let slot = if ptr == body {
            0
        } else if ptr == caption || (original.is_some() && rd(row, 4)? == 0x8de && bytes(ram, ptr) == original) {
            1
        } else {
            continue;
        };
        if ids[slot]
            .replace(u32::from_le_bytes(row[4..8].try_into().ok()?))
            .is_some()
        {
            return None;
        }
    }
    let kind = classify(ids[0]?, ids[1]?)?;
    // The single-response reader also excludes competing bank and retained prompts.
    let f = super::orbit_message::read(ram)?;
    Some((f, (kind, body, caption)))
}

// A Game Over body alone can never authorize a replacement.
fn game_over(ram: &[u8]) -> bool {
    if orbit_passage::dialog(ram) != Some(1) { return false; }
    let Some((bank, n)) = orbit_passage::bank(ram) else { return false };
    let Some(table) = ram.get(bank as usize..(bank + 16 * n) as usize) else { return false };
    let body = rd(ram, BODY);
    table.chunks_exact(16).any(|row| rd(row, 4) == Some(0x11f5) && rd(row, 0) == body)
}

pub(super) fn capture(ram: &[u8], field: u64, ordinary: Option<Facts>) -> Option<Facts> {
    if !crate::orbit::enabled() || !crate::pause_root::draw::enabled() {
        return ordinary;
    }
    let pic = field.wrapping_add(1);
    let mut tag = None;
    // Until C211 is proven, neither a generic parse nor an exact pair can own Game Over.
    let facts = if game_over(ram) { None } else { ordinary };
    if tag.is_none() && let Some((body,button))=facts.as_ref().and_then(|f|crate::c09_menu::modal(ram,f)) {
        tag=Some((Kind::Localized,body,button));
    }
    let mut frames = lock(&FRAMES);
    if rac_engine::serve::first(field) == 0 {
        frames.fill_with(|| None);
    }
    frames[pic as usize % N] = facts.as_ref().map(|f| Frame {
        pic,
        msg: rd(ram, crate::nm1_native::MSG_W).unwrap_or_default(),
        facts: f.clone(),
        slots: [rd(ram, BODY), rd(ram, BUTTON)],
        tag,
    });
    facts
}

pub(crate) fn still_owned(ram: &[u8], field: u64) -> bool {
    let pic = field.wrapping_add(1);
    let frames = lock(&FRAMES);
    let Some(frame) = frames[pic as usize % N].as_ref().filter(|f| f.pic == pic) else {
        return false;
    };
    matches_live(frame, ram)
}

fn matches_live(frame: &Frame, ram: &[u8]) -> bool {
    orbit_passage::dialog(ram) == Some(1)
        && rd(ram, crate::nm1_native::MSG_W) == Some(frame.msg)
        && frame.slots == [rd(ram, BODY), rd(ram, BUTTON)]
}

pub(super) fn release(pic: u64) {
    let mut frames = lock(&FRAMES);
    let slot = &mut frames[pic as usize % N];
    if slot.as_ref().is_some_and(|f| f.pic == pic) { *slot = None; }
}

// A pre-step observation cannot keep a closed or replaced box on the next picture.
pub(crate) fn finish(ram: &[u8], pic: u64) {
    let mut frames = lock(&FRAMES);
    let slot = &mut frames[pic as usize % N];
    if slot.as_ref().is_some_and(|f| f.pic == pic && !matches_live(f, ram)) {
        *slot = None;
    }
}

pub(super) fn has_picture(pic: u64) -> bool {
    lock(&FRAMES)[pic as usize % N].as_ref().is_some_and(|f| f.pic == pic)
}

pub(super) fn picture(pic: u64) -> Option<(Facts, Option<Kind>)> {
    let frames = lock(&FRAMES);
    let f = frames[pic as usize % N].as_ref().filter(|f| f.pic == pic)?;
    Some((f.facts.clone(), f.tag.map(|t| t.0)))
}

pub(super) fn decorate(out: &mut Vec<Prim>, rect: Rect, pic: u64, _kind: Kind) {
    if _kind==Kind::Localized {
        rac_engine::ui::orbit::c09_pages::edges(out,rect,true);
    } else {passage::badge(out, rect, pic);}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn button_and_body_must_agree() {
        assert_eq!(classify(0x1b3, 0x8de), None);
        assert_eq!(classify(0x11f5, 0x2cc), None);
        assert_eq!(classify(0xb75, 0x8de), None);
        assert_eq!(classify(0x11f5, 0x8de), Some(Kind::Continue));
    }
}
