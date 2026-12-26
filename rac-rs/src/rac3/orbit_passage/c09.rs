//! C09. Only accept the PAL display branch, never the award setter.
use super::{Art, exit_flag, LEVEL, LOADER, STEP, tiers::SITES as TOASTS, eligible, tips};
use crate::{kbm_prompts, menu_sites, pause_root::rd};
use ee_oracle::cpu::Cpu;
use rac_engine::{
    ui::orbit::c09_pages::{Card, Style},
};

pub(super) fn ready(ram: &[u8]) -> bool {
    eligible()
        && rd(ram, LOADER) == Some(5)
        && exit_flag(ram) == Some(0) // [b159 P11c-1]
        && super::dialog(ram) == Some(0)
        && !crate::orbit::wheel_active()
}

pub(super) fn raw(ram: &[u8], p: u32, max: usize) -> Option<&[u8]> {
    if p < 0x100000 {
        return None;
    }
    let tail = ram.get(p as usize..)?;
    let n = tail.iter().take(max + 1).position(|&b| b == 0)?;
    (n > 0).then_some(&tail[..n])
}

pub(super) fn bank(ram: &[u8], get: u32) -> Option<&[u8]> {
    let (p, n) = menu_sites::bank_for_get(ram, get)?;
    ram.get(p as usize..(p + 16 * n) as usize)
}
pub(super) fn lookup(table: &[u8], id: u32) -> Option<u32> {
    rd(table.chunks_exact(16).find(|r| rd(r, 4) == Some(id))?, 0)
}

// [I] A title in the bank does not imply a sender. These are allowed
// copies only, compared against the ENTIRE currently painted message.
fn style(id: u32) -> Option<Style> {
    match id {
        0xc93 | 0xae0..=0xaee | 0xaef..=0xaf7 | 0x14eb | 0xc55 | 0xc75..=0xc78 => {
            Some(Style::Pickup)
        }
        0x1164 | 0x17f9 | 0x1a5d | 0x1a5e | 0x174f | 0x728..=0x72a => Some(Style::Unlock),
        0x2b8 | 0x8d3 | 0x8d4 => Some(Style::Win),
        0x58c | 0x58b => Some(Style::Loss),
        _ => None,
    }
}

pub(super) fn card(style: Style, bytes: &[u8]) -> Option<Card> {
    if bytes.is_empty() || bytes.len() > 440 || bytes.contains(&b'%') {
        return None;
    }
    let mut parts = Vec::new();
    // Split only at a real PAL line break, never inside an accent pair.
    let mut i = 0;
    let mut start = 0;
    while i <= bytes.len() {
        if i < bytes.len() && bytes[i] == 0x80 {
            i += 2;
            if i > bytes.len() {
                return None;
            }
            continue;
        }
        if i == bytes.len() || bytes[i] == 1 {
            if i > start && bytes[start..i].iter().any(|b| *b != 32) {
                parts.push(tips::pieces(&bytes[start..i], kbm_prompts::keyboard())?);
            }
            start = i + 1;
        }
        i += 1;
    }
    Card::fit(style, parts)
}

// [C] C193 uses +4610. C199 and the gadget route use +4ed0.
// The PAL setter replaces 01 with NUL and stores a pointer per line.
// Refuse stale tails, unexpected line tables and truncation.
fn same(ram: &[u8], slot: u32, n: u32, b: &[u8]) -> bool {
    if b.is_empty() || b.len() > 253 || b.split(|&v| v == 1).count() != n as usize {
        return false;
    }
    let mut p = slot + 0x88;
    for (i, s) in b.split(|&v| v == 1).enumerate() {
        if rd(ram, slot + 0x1b8 + i as u32 * 4) != Some(p) || raw(ram, p, 253) != Some(s) {
            return false;
        }
        p += s.len() as u32 + 1;
    }
    true
}

fn read(c: &Cpu) -> Option<(Card, bool)> {
    let r = &c.mem.ram;
    let level = rd(r, LEVEL)?;
    let t = TOASTS
        .iter()
        .find(|t| t.level == level && c.pc == t.paint.0 && c.g(31) as u32 == t.caller.0 + 0x7c)?;
    let base = rd(r, t.heap)?;
    let slot = c.g(4) as u32;
    if !(0x100000..=0x1fffd00).contains(&slot)
        || c.g(16) as u32 != slot
        || !matches!(
            slot.checked_sub(base)?.checked_sub(0x1fca8)?,
            0x4610 | 0x4ed0
        )
        || rd(r, slot + 0x1a8)? != 0
        || rd(r, slot + 0x1a4)? != 1
        || rd(r, slot + 0x198)? > 300
        || !t.caller.valid(c)
        || !ready(r)
        || !crate::pause_root::draw::world_only(r)
    {
        return None;
    }
    let n = rd(r, slot + 0x190)?;
    if !(1..=4).contains(&n) || rd(r, slot + 0x1b8)? != slot + 0x88 {
        return None;
    }
    // The paint sets font 1. Do not lose that side effect.
    if rd(r, 0x1d55e8)? != 1
        || rd(r, t.font_ptr)? != t.font
        || rd(r, t.font_ptr + 4)? != t.font + 128
        || (0..3).any(|i| rd(r, 0x1d55c0 + 4 * i) != rd(r, 0x1d55d4 + 8 * i))
    {
        return None;
    }
    for row in bank(r, t.get)?.chunks_exact(16) {
        let Some(kind) = style(rd(row, 4)?) else {
            continue;
        };
        let Some(b) = raw(r, rd(row, 0)?, 253) else {
            continue;
        };
        if same(r, slot, n, b) {
            let proven = match (rd(row, 4)?, slot - base - 0x1fca8) {
                (0xc93, 0x4610) | (0xaf0 | 0x14eb, 0x4ed0) => true,
                _ => false,
            };
            return Some((card(kind, b)?, proven));
        }
    }
    None
}

pub(super) fn owned(c: &Cpu, _: &'static str) -> Option<u64> {
    STEP.with_borrow_mut(|s| {
        let k = s.field?;
        if s.tip.is_some() || s.notice.is_some() || s.arena.is_some() {
            return None;
        }
        let (card, proven) = read(c)?;
        if !proven {
            s.skin = true;
            return None;
        }
        s.notice = Some(Art::Dispatch(card));
        Some(k)
    })
}

// C207's 01dc sprite is drawn by the guest between trim and text.
// The plate is off to its right. Never suppress the icon call.
pub(super) fn tutorial(id: u32, art: u32, b: &[u8]) -> Option<Card> {
    let style = match (id, art) {
        (0x10a9, 0x1dc) => Style::Hacker,
        (0x1164 | 0x174f | 0x15d3, 0x569a | 0) => Style::Guide,
        _ => return None,
    };
    card(style, b)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_copy() {
        let mut r = vec![0u8; 0x100300];
        let slot = 0x100000;
        r[0x100088..0x10008c].copy_from_slice(b"a\0b\0");
        for (i, p) in [0x100088u32, 0x10008a].iter().enumerate() {
            let a = 0x1001b8 + i * 4;
            r[a..a + 4].copy_from_slice(&p.to_le_bytes());
        }
        assert!(same(&r, slot, 2, b"a\x01b"));
        assert!(!same(&r, slot, 1, b"a\x01b"));
        assert!(!same(&r, slot, 2, b"a\x01c"));
        assert!(style(0x186a).is_none());
    }
}
