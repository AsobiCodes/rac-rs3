//! Direct PAL calls, independent of arena list selection and reward timing.
//! Measure runs first. Claim only a verified uninterrupted panel/trim/text path.
use super::{
    Art, LEVEL, STEP, Span,
    c09::{self, bank, lookup, raw},
    c09_sites::EXTRA,
    sites::SITES,
};
use crate::{nm3_hand, pause_root::rd};
use ee_oracle::cpu::Cpu;
use rac_engine::{
    draw_gate::Row,
    ui::orbit::c09_pages::{Card, Style},
};

struct Site {
    level: u32,
    caller: Span,
    panel: u32,
    trim: u32,
    text: u32,
}
const ROUTES: &[Site] = &[
    Site {
        level: 3,
        caller: Span(0x330530, 0x2a0, 0xdac753b26e1badf0),
        panel: 0x330714,
        trim: 0x33076c,
        text: 0x3307a4,
    },
    Site {
        level: 7,
        caller: Span(0x3c1eb8, 0x328, 0x3e8075c4f093c17c),
        panel: 0x3c2124,
        trim: 0x3c217c,
        text: 0x3c21b4,
    },
    Site {
        level: 7,
        caller: Span(0x495720, 0x23c, 0x7a7ea4b443b9de9d),
        panel: 0x4958b0,
        trim: 0x495908,
        text: 0x495940,
    },
];

pub(super) struct Deal {
    site: &'static Site,
    trim: u32,
    layout: u32,
    ptr: u32,
    trimmed: bool,
    card: Card,
}

fn help(level: u32) -> Option<&'static super::Site> {
    SITES.iter().chain(EXTRA).find(|s| s.level == level)
}

// [C] Only mode 1 calls the class description callback. Mode 2 is the
// challenge launch fade. Keep the underlying retail tree, including dim.
pub(crate) fn nested(r: &[u8]) -> bool {
    rd(r, LEVEL) == Some(7)
        && r.get(0x1d90d0) == Some(&1)
        && rd(r, 0x4955ec) == Some(0x9383c820)
        && rd(r, 0x49537c) == Some(0x9382c820)
}
fn prepare(c: &Cpu) -> Option<Deal> {
    let r = &c.mem.ram;
    let level = rd(r, LEVEL)?;
    let site = ROUTES
        .iter()
        .find(|s| s.level == level && s.panel == c.g(31) as u32)?;
    let h = help(level)?;
    if h.panel.0 != c.pc
        || !c09::ready(r)
        || !site.caller.valid(c)
        || !h.trim.valid(c)
        || !h.layout.valid(c)
        || !nm3_hand::known(c, h.layout.0)
    {
        return None;
    }
    let sp = c.g(29) as u32;
    if !(0x100000..=0x1fffb00).contains(&sp) {
        return None;
    }
    let ptr = sp + 16;
    let text = raw(r, ptr, 440)?;
    let table = bank(r, h.draw - 0x1364)?;
    let value = |id| raw(r, lookup(table, id)?, 440);
    let kind = if site.text == 0x495940 {
        if !nested(r) || c.g(28) as u32 != 0x1dc8b0 {
            return None;
        }
        let body = text
            .strip_suffix(value(0xcd5)?)?
            .strip_suffix(b"\x01\x01")?;
        if !table
            .chunks_exact(16)
            .any(|e| rd(e, 0).and_then(|p| raw(r, p, 440)) == Some(body))
        {
            return None;
        }
        Style::Brief
    } else {
        if !crate::pause_root::draw::world_only(r) {
            return None;
        }
        let p = c.g(19) as u32;
        if !(0x100000..=0x1fffe00).contains(&p) || p & 3 != 0 {
            return None;
        }
        let code = rd(r, p + if level == 7 { 0x30 } else { 0x108 })? as i32;
        let (id, kind) = match (level, code) {
            (_, 0) => (0x58b, Style::Loss),
            (7, -2) => (0x185e, Style::Loss),
            (7, -3) => (0x1660, Style::Loss),
            (7, -1) | (3, -2) | (_, 1..=i32::MAX) => (0x269, Style::Win),
            _ => return None,
        };
        // Validate all optional copy, including the actual signed decimal
        // amount as formatted by PAL. The plate uses the stack bytes themselves.
        let mut expected = value(id)?.to_vec();
        if code > 0 {
            expected.extend_from_slice(b"\x01\x01");
            expected.extend_from_slice(value(0x125c)?);
            expected.push(b' ');
            expected.extend_from_slice(code.to_string().as_bytes());
            expected.push(b' ');
            expected.extend_from_slice(value(0x282)?);
        }
        if level == 7 && *r.get((p + 0x3b) as usize)? != 0 {
            expected.extend_from_slice(b"\x01\x01");
            expected.extend_from_slice(value(0x12b3)?);
        }
        if text != expected.as_slice() {
            return None;
        }
        kind
    };
    Some(Deal {
        site,
        trim: h.trim.0,
        layout: h.layout.0,
        ptr,
        trimmed: false,
        card: c09::card(kind, text)?,
    })
}

fn owned(c: &Cpu, kind: &'static str) -> Option<u64> {
    STEP.with_borrow_mut(|s| {
        let k = s.field?;
        match kind {
            "orbit-result-panel" if s.tip.is_none() && s.notice.is_none() && s.arena.is_none() => {
                s.arena = Some(prepare(c)?)
            }
            "orbit-result-trim" => {
                let d = s.arena.as_mut()?;
                if d.trimmed
                    || c.pc != d.trim
                    || c.g(31) as u32 != d.site.trim
                    || (c.g(29) as u32).checked_add(16)? != d.ptr
                {
                    return None;
                }
                d.trimmed = true;
            }
            _ => return None,
        }
        Some(k)
    })
}

pub(super) fn consume(c: &Cpu) -> bool {
    if !ROUTES.iter().any(|a| a.text == c.g(31) as u32) {
        return false;
    }
    STEP.with_borrow_mut(|s| {
        let Some(d) = s.arena.as_ref() else {
            return false;
        };
        if !d.trimmed || c.pc != d.layout || c.g(31) as u32 != d.site.text || c.g(6) as u32 != d.ptr
        {
            return false;
        }
        s.notice = Some(Art::Dispatch(d.card.clone()));
        s.arena = None;
        true
    })
}
pub(super) fn register(rows: &mut Vec<Row>) {
    for s in ROUTES {
        let Some(h) = help(s.level) else { continue };
        for (Span(entry, len, hash), ra, kind) in [
            (h.panel, s.panel, "orbit-result-panel"),
            (h.trim, s.trim, "orbit-result-trim"),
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
}
