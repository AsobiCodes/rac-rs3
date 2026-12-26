//! Two Veldin PAL callers. Leave all setters, timer updates and other
//! invocations of the same renderer alone.
use super::{Art, exit_flag, LEVEL, LOADER, STEP, Span, eligible};
use crate::{menu_sites, orbit_notices, pause_root::rd};
use ee_oracle::cpu::Cpu;
use rac_engine::draw_gate::Row;
const CARD: Span = Span(0x415f88, 0xe40, 0x1c6372f0b78d246d);
const TOAST: Span = Span(0x4cf120, 0xb0, 0xd2f34673c66419cc);

fn cstr(data: &[u8]) -> Option<&[u8]> {
    let n = data.iter().take(1024).position(|&b| b == 0)?;
    data.get(..n)
}

fn bank_text(ram: &[u8], id: u32) -> Option<(u32, &[u8])> {
    let (b, n) = menu_sites::bank_for_get(ram, 0x41a878)?;
    let table = ram.get(b as usize..(b + 16 * n) as usize)?;
    let r = table
        .chunks_exact(16)
        .find(|r| r[4..8] == id.to_le_bytes())?;
    let p = u32::from_le_bytes(r[..4].try_into().ok()?);
    if p < 0x100000 {
        return None;
    }
    Some((p, cstr(ram.get(p as usize..)?)?))
}

// [C] World case 2. SPR contains the original first paragraph followed
// by five line breaks added for the live, separately rendered save icon.
fn saving(c: &Cpu) -> Option<Art> {
    let ram = &c.mem.ram;
    if !CARD.valid(c)
        || rd(ram, 0x1ea700)? != 2
        || c.g(6) as u32 != 0x70000000
        || rd(ram, 0x1d67c8)? == 0
        || c.g(4) as u32 != (c.g(29) as u32).checked_add(0x210)?
    {
        return None;
    }
    let raw = cstr(&c.mem.spr)?.strip_suffix(&[1, 1, 1, 1, 1])?;
    if raw != bank_text(ram, 0xb75)?.1 || raw.contains(&1) || raw.len() > 210 {
        return None;
    }
    let body = orbit_notices::decode(raw, false)?;
    let t3 = c.g(11) as u32;
    let hint = if rd(ram, 0x1ea71c)? as i32 >= 101 {
        let (p, label) = bank_text(ram, 0x8de)?;
        if (p != t3 && crate::kbm_prompts::prompt_original(ram, t3) != Some(label))
            || label.first() != Some(&0x10) {
            return None;
        }
        let caption = orbit_notices::decode(&label[1..], false)?;
        let key = crate::kbm_prompts::keyboard().then(|| crate::kbm_prompts::response_key(0x40));
        Some((key, caption))
    } else {
        if t3 != 0x1d65a0 || cstr(ram.get(t3 as usize..)?)? != b" " {
            return None;
        }
        None
    };
    Some(Art::Saving(body, hint))
}

// [C] The post routine copies a string, then a different function ticks
// the timer. Only intercept the actual one-line presentation call.
fn award(c: &Cpu) -> Option<Art> {
    let ram = &c.mem.ram;
    let base = rd(ram, 0x1d67c8)?;
    let slot = base.checked_add(0x1fca8 + 0x4610)?;
    if !TOAST.valid(c)
        || !(0x100000..=0x1fffd00).contains(&slot)
        || c.g(4) as u32 != slot
        || c.g(16) as u32 != slot
        || rd(ram, slot + 0x1a8)? != 0
        || rd(ram, slot + 0x1a4)? != 1
        || rd(ram, slot + 0x190)? != 1
        || rd(ram, slot + 0x1b8)? != slot + 0x88
        || rd(ram, slot + 0x198)? > 150
    {
        return None;
    }
    // For this branch the renderer sets font 1. Decline if this would
    // change any persistent font word (40fb70..40fbe4).
    if rd(ram, 0x1d55e8)? != 1
        || rd(ram, 0x1d64f0)? != 0x2c5540
        || rd(ram, 0x1d64f4)? != 0x2c55c0
        || [0, 1, 2]
            .into_iter()
            .any(|i| rd(ram, 0x1d55c0 + 4 * i) != rd(ram, 0x1d55d4 + 8 * i))
    {
        return None;
    }
    let raw = cstr(ram.get((slot + 0x88) as usize..(slot + 0x188) as usize)?)?;
    if raw.is_empty() || raw.len() > 180 || raw.contains(&b'%') {
        return None;
    }
    let (b, n) = menu_sites::bank_for_get(ram, 0x41a878)?;
    let table = ram.get(b as usize..(b + 16 * n) as usize)?;
    for r in table.chunks_exact(16) {
        let id = u32::from_le_bytes(r[4..8].try_into().ok()?);
        if !matches!(id, 0x6c8 | 0x6c6 | 0x12b2) {
            continue;
        }
        let p = u32::from_le_bytes(r[..4].try_into().ok()?) as usize;
        if p >= 0x100000 && cstr(ram.get(p..)?)? == raw {
            return Some(Art::Award(orbit_notices::decode(raw, false)?));
        }
    }
    None
}

fn owned(c: &Cpu, kind: &'static str) -> Option<u64> {
    let ram = &c.mem.ram;
    if !eligible()
        || crate::pause_root::paused()
        || crate::orbit::wheel_active()
        || rd(ram, LEVEL)? != 1
        || rd(ram, LOADER)? != 5
        || exit_flag(ram)? != 0 // [b159 P11c-1]
    {
        return None;
    }
    STEP.with_borrow_mut(|s| {
        let field = s.field?;
        if s.tip.is_some() || s.notice.is_some() || s.arena.is_some() {
            return None;
        }
        let art = match kind {
            "orbit-save-help" => saving(c)?,
            "orbit-earned" if super::dialog(ram)? != 1 => award(c)?,
            _ => return None,
        };
        if !matches!(art, Art::Saving(..)) { s.notice = Some(art); }
        Some(field)
    })
}

fn both(c:&Cpu,kind:&'static str)->Option<u64>{
    owned(c,kind).or_else(|| super::awards::other(c,kind))
}
pub(super) fn register(rows: &mut Vec<Row>) {
    rows.push(Row {
        entry: 0x436150,
        len: 0x8c,
        hash: 0x9fdc87b19e62d6f4,
        from: Some(0x4161f0),
        kind: "orbit-save-help",
        owned,
        logic: Some(crate::pause_root::draw::world_args),
    });
    rows.push(Row {
        entry: 0x4ceae0,
        len: 0x634,
        hash: 0x5b09eba5ea55ef31,
        from: Some(0x4cf19c),
        kind: "orbit-earned",
        owned:both,
        logic: None,
    });
}
