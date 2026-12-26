//! SCES-52456. Draw-local copy only. No timing based on the host clock.
use super::{Art, LEVEL, LOADER, STEP, Span, eligible};
use crate::{menu_sites, pause_root::rd};
use ee_oracle::cpu::Cpu;
use rac_engine::draw_gate::Row;
use rac_engine::ui::orbit::passage::Piece;
use std::sync::Arc;

mod market;
mod plate;
pub(crate) use market::{begin_shop, shop_draw, shop_picture, supplement, unsupported};
pub(super) use plate::paint;

#[derive(Clone)]
pub(super) enum Card {
    Imprint {
        legal: String,
        publisher: String,
        light: f32,
    },
    Studio(String, f32),
    Start(String, u32, bool),
    Offer(Arc<[Piece]>),
    Monitor,
}

// [C] Only actual front-end calls. The same text leaves are used by many pages.
const LOGOS: Span = Span(0x381c98, 0x6bc, 0xfc4165b20f75d842);
const START: Span = Span(0x38a798, 0x160, 0x5d9b1c9c1791e284);
const LAYOUT: Span = Span(0x38fdf8, 0x970, 0x323a5b73ce78337b);
const LINE: Span = Span(0x38ebc8, 0x890, 0x9b5ec4196d9279d6);

fn raw(ram: &[u8], p: u32, max: usize) -> Option<&[u8]> {
    if !(0x90000..0x2000000).contains(&p) {
        return None;
    }
    let bytes = ram.get(p as usize..)?;
    let n = bytes.iter().take(max).position(|b| *b == 0)?;
    bytes.get(..n).filter(|s| !s.is_empty())
}
fn bank(ram: &[u8], get: u32, id: u32) -> Option<(u32, &[u8])> {
    let (b, n) = menu_sites::bank_for_get(ram, get)?;
    let row = ram
        .get(b as usize..(b + 16 * n) as usize)?
        .chunks_exact(16)
        .find(|r| r[4..8] == id.to_le_bytes())?;
    let p = u32::from_le_bytes(row[..4].try_into().ok()?);
    Some((p, raw(ram, p, 1024)?))
}
fn front_text(c: &Cpu, id: u32, reg: usize) -> Option<String> {
    let (p, b) = bank(&c.mem.ram, 0x3823d0, id)?;
    if c.g(reg as _) as u32 != p {
        return None;
    }
    let mut s = String::new();
    let mut it = b.iter().copied();
    while let Some(v) = it.next() {
        match v {
            1 => s.push('\n'),
            0x20..=0x7e => s.push(v as char),
            0x80 => s.push(crate::l10n::letter(it.next()?)), // [b159 P12c-1] an unknown letter is a gap, not "no text"
            _ => return None,
        }
    }
    Some(s)
}

fn front(c: &Cpu, prior: Option<&Art>) -> Option<Card> {
    let ram = &c.mem.ram;
    if rd(ram, LEVEL)? != u32::MAX
        || !crate::modern2_title::enabled()
        || crate::modern2_title::is_up(ram)
        || rd(ram, 0x1d9bfc)? != 0
    {
        return None;
    }
    let ra = c.g(31) as u32;
    if ra == 0x38a8d4 {
        if prior.is_some()
            || !START.valid(c)
            || rd(ram, 0x1d4d40)? != 1
            || rd(ram, 0x227400)? == 0
            || !LINE.valid(c)
        {
            return None;
        }
        return Some(Card::Start(
            front_text(c, 0x244, 5)?,
            c.g(4) as u32,
            *ram.get(0x1439fd)? != 0,
        ));
    }
    if !LOGOS.valid(c) || !LAYOUT.valid(c) || c.g(5) as u32 != c.g(17) as u32 {
        return None;
    }
    let light = (c.g(5) as u32 & 255) as f32 / 224.;
    let phase = rd(ram, 0x1d5690)?;
    match (phase, ra, prior) {
        (4, 0x382030, None) => Some(Card::Imprint {
            legal: front_text(c, 0x242, 6)?,
            publisher: String::new(),
            light,
        }),
        (4, 0x382088, None) => Some(Card::Imprint {
            legal: String::new(),
            publisher: front_text(c, 0x245, 6)?,
            light,
        }),
        (
            4,
            0x382088,
            Some(Art::Signal(Card::Imprint {
                legal, publisher, ..
            })),
        ) if publisher.is_empty() => Some(Card::Imprint {
            legal: legal.clone(),
            publisher: front_text(c, 0x245, 6)?,
            light,
        }),
        (6, 0x382154, None) => Some(Card::Studio(front_text(c, 0x1b75, 6)?, light)),
        _ => None,
    }
}

// Both %d fields must already be expanded by the guest. Keep the actual byte
// sequence, including the keyboard substitution and colour runs, for painting.
fn matches_quote(fmt: &[u8], actual: &[u8]) -> bool {
    let mut rest = actual;
    let mut pat = fmt;
    for _ in 0..2 {
        let Some(i) = pat.windows(2).position(|p| p == b"%d") else {
            return false;
        };
        let Some(tail) = rest.strip_prefix(&pat[..i]) else {
            return false;
        };
        let n = tail.iter().take_while(|c| c.is_ascii_digit()).count();
        if !(1..=10).contains(&n) {
            return false;
        }
        rest = &tail[n..];
        pat = &pat[i + 2..];
    }
    !pat.contains(&b'%') && rest == pat
}

const PDA: Span = Span(0x4c3628, 0x634, 0xbe0fa14e1785c84f);
const SEWER: Span = Span(0x496818, 0x634, 0x7b45a5cbff84b735);

fn offer(c: &Cpu) -> Option<Card> {
    let ram = &c.mem.ram;
    if rd(ram, LOADER)? != 5 || super::exit_flag(ram)? != 0 || super::dialog(ram)? != 0 {
        return None;
    }
    let (leaf, caller, owner, get, font, ids) = match (rd(ram, LEVEL)?, c.g(31) as u32) {
        (19, 0x4c3ce4) => (
            PDA,
            Span(0x4c3c68, 0xb0, 0xecd3b22267738fb4),
            0x1d6808,
            0x40fcd0,
            0x2c7f80,
            [0xf02, 0xf03],
        ),
        (28, 0x496ed4) => (
            SEWER,
            Span(0x496e58, 0xb0, 0xfdf81d364bd2566c),
            0x1d67c8,
            0x3e6b18,
            0x2c28c0,
            [0x1949, 0xbf3],
        ),
        _ => return None,
    };
    let slot = rd(ram, owner)?.checked_add(0x1fca8 + 0x4ed0)?;
    let gp = c.g(28) as u32;
    let metrics = gp.checked_sub(if owner == 0x1d6808 { 0x6380 } else { 0x63c0 })?;
    if !leaf.valid(c)
        || !caller.valid(c)
        || !(0x100000..=0x1fffd00).contains(&slot)
        || c.g(4) as u32 != slot
        || c.g(16) as u32 != slot
        || rd(ram, slot + 0x1a8)? != 0
        || rd(ram, slot + 0x1a4)? != 1
        || rd(ram, slot + 0x190)? != 1
        || rd(ram, slot + 0x1b8)? != slot + 0x88
        || rd(ram, slot + 0x198)? > 1
        || gp != 0x1dc8b0
        || rd(ram, 0x1d55e8)? != 1
        || rd(ram, metrics)? != font
        || rd(ram, metrics + 4)? != font + 128
        || (0..3).any(|i| rd(ram, 0x1d55c0 + 4 * i) != rd(ram, 0x1d55d4 + 8 * i))
    {
        return None;
    }
    let live = raw(ram, slot + 0x88, 256)?;
    for id in ids {
        let Some((_, fmt)) = bank(ram, get, id) else {
            continue;
        };
        let fmt = crate::kbm_prompts::description(fmt, crate::kbm_prompts::keyboard());
        let ok = if owner == 0x1d6808 {
            live == fmt.as_ref()
        } else {
            matches_quote(&fmt, live)
        };
        if ok {
            return Some(Card::Offer(super::tips::pieces(live, false)?));
        }
    }
    None
}

pub(super) fn owned(c: &Cpu, kind: &'static str) -> Option<u64> {
    if !eligible()
        || crate::pause_root::paused()
        || crate::native::picture() != crate::native::Picture::Native
    {
        return None;
    }
    STEP.with_borrow_mut(|s| {
        let field = s.field?;
        if s.tip.is_some() || s.arena.is_some() {
            return None;
        }
        let card = match kind {
            "orbit-intro" => front(c, s.notice.as_ref())?,
            "orbit-trade" if s.notice.is_none() => offer(c)?,
            _ => return None,
        };
        s.notice = Some(Art::Signal(card));
        Some(field)
    })
}
pub(super) fn register(rows: &mut Vec<Row>) {
    for (Span(entry, len, hash), ra, kind) in [
        (LAYOUT, 0x382030, "orbit-intro"),
        (LAYOUT, 0x382088, "orbit-intro"),
        (LAYOUT, 0x382154, "orbit-intro"),
        (LINE, 0x38a8d4, "orbit-intro"),
    ] {
        rows.push(Row {
            entry,
            len,
            hash,
            from: Some(ra),
            kind,
            owned,
            logic: None,
        });
    }
}
pub(super) fn monitor(ram: &[u8]) -> bool {
    crate::native::picture() == crate::native::Picture::Native
        && rd(ram, LOADER) == Some(5)
        && super::exit_flag(ram) == Some(0) // [b159 P11c-1]
        && crate::ship_monitor::active(ram)
}
#[cfg(test)]
mod tests {
    #[test]
    fn exact_format() {
        let f = b"\x12 %d aa %d bb";
        assert!(super::matches_quote(f, b"\x12 7 aa 14000 bb"));
        for bad in [
            b"\x12  aa 11 bb".as_slice(),
            b"\x12 7 aa -1 bb",
            b"\x12 7 aa 9 bb!",
            b"\x12 %d aa %d bb",
        ] {
            assert!(!super::matches_quote(f, bad));
        }
    }
}
