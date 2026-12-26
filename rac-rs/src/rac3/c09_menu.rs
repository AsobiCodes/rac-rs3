//! Same-field adaptations of M's existing root, mission and dialog owners.
//! These do not post messages, advance a cursor or enqueue an answer.
use crate::{
    menu_sites, orbit_notices,
    pause_root::{self, Facts, rd},
};
use rac_engine::ui::{
    orbit::c09_pages,
    prim::{Prim, Rect},
};
use std::sync::Mutex;

#[derive(Clone)]
pub(crate) struct Challenge {
    pic: u64,
    pub root: Facts,
    pub question: Option<[String; 3]>,
}
static FRAMES: Mutex<[Option<Challenge>; 64]> = Mutex::new([const { None }; 64]);

fn read(ram: &[u8], handler: u32, f: &Facts, ask: bool, pic: u64) -> Option<Challenge> {
    if f.rows.len() != 9 || f.rows.first()?.text != 0x1663 || f.texts.len() != 9 {
        return None;
    }
    let (b, n) = menu_sites::text_bank(ram, handler)?;
    let rows = ram.get(b as usize..(b + 16 * n) as usize)?;
    let string = |id: u32, prefix: Option<u8>| {
        let row = rows.chunks_exact(16).find(|e| rd(e, 4) == Some(id))?;
        let ptr = rd(row, 0)?;
        if ptr < 0x100000 {
            return None;
        }
        let tail = ram.get(ptr as usize..)?;
        let raw = tail.get(..tail.iter().take(400).position(|&b| b == 0)?)?;
        let body = if let Some(tag) = prefix {
            raw.strip_prefix(&[tag])?
        } else {
            raw
        };
        orbit_notices::decode(body, false)
    };
    let mut root = f.clone();
    for (row, t) in root.rows.iter().zip(root.texts.iter_mut()) {
        *t = Some(string(row.text, None)?);
    }
    // L7 47e0bc..47e100. These are not 166b, nor the strings in
    // modern2_optlist_page. The controls remain the existing native ones.
    let question = if ask {
        Some([
            string(0x1031, None)?,
            string(0x8e2, Some(0x10))?,
            string(0x8df, Some(0x12))?,
        ])
    } else {
        None
    };
    Some(Challenge {
        pic,
        root,
        question,
    })
}

pub(crate) fn capture(ram: &[u8], k: u64, handler: u32, f: Option<&Facts>, ask: bool) {
    if !pause_root::draw::enabled() {
        return;
    }
    let pic = k.wrapping_add(1);
    let packet = f.and_then(|f| read(ram, handler, f, ask, pic));
    let mut frames = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
    if k == 0 {
        frames.fill_with(|| None)
    }
    frames[pic as usize % 64] = packet;
}

pub(crate) fn challenge(pic: u64) -> Option<Challenge> {
    if !pause_root::draw::enabled() {
        return None;
    }
    FRAMES.lock().unwrap_or_else(|e| e.into_inner())[pic as usize % 64]
        .as_ref()
        .filter(|v| v.pic == pic)
        .cloned()
}

pub(crate) fn root_trim(out: &mut Vec<Prim>, dialog: Option<Rect>) {
    c09_pages::edges(
        out,
        dialog.unwrap_or(Rect::new(14., 106., 1252., 486.)),
        dialog.is_some(),
    );
}

// The record, not "all done" arithmetic, selects a localized description.
pub(crate) fn mission(id: u32, copy: Option<&str>) -> bool {
    matches!(id, 0x8d3 | 0x8d4) && copy.is_some_and(|s| !s.is_empty())
}

// C164/C167/C170 are conditional skins only. No extra response,
// default action or fabricated dialog. Accept only the ordinary reader's
// complete response set and the matching live body and first button.
pub(crate) fn modal(ram: &[u8], f: &crate::p2k_box::Facts) -> Option<(u32, u32)> {
    if crate::orbit_passage::dialog(ram) != Some(1) || f.buttons.is_empty() {
        return None;
    }
    let body = rd(ram, 0x1fff8f0)?;
    let button = rd(ram, 0x1fff8c0)?;
    let (base, n) = crate::orbit_passage::bank(ram)?;
    let table = ram.get(base as usize..(base + 16 * n) as usize)?;
    let id = |p| rd(table.chunks_exact(16).find(|row| rd(row, 0) == Some(p))?, 4);
    let b = id(body)?;
    let a = id(button)?;
    if !matches!(
        b,
        0x220 | 0x2d0 | 0x16d8 | 0x17f9 | 0x1a5d | 0x1a5e | 0x728..=0x72a
    ) && a != 0x280
    {
        return None;
    }
    if !(0x100000..0x2000000).contains(&body) || !(0x100000..0x2000000).contains(&button) {
        return None;
    }
    let value = |p: u32| {
        let tail = ram.get(p as usize..)?;
        tail.get(..tail.iter().take(768).position(|&b| b == 0)?)
    };
    let raw = value(button)?;
    let bit = match raw.first()? {
        0x10 => 0x40,
        0x11 => 0x20,
        0x12 => 0x10,
        _ => return None,
    };
    if f.buttons.first()? != &(bit, orbit_notices::decode(&raw[1..], false)?)
        || f.lines
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            != orbit_notices::decode(value(body)?, crate::kbm_prompts::keyboard())?
    {
        return None;
    }
    Some((body, button))
}
