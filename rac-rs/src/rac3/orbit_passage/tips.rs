//! C182/183. One transaction across the three verified drawing calls.
//! The caller (including timers, evaluation of help options, measurement,
//! animation and stores) still executes in the guest.
use super::{exit_flag, LEVEL, LOADER, Piece, STEP, Site, Step, eligible, sites::SITES};
use crate::{kbm_prompts as keys, menu_sites, nm3_hand, orbit_notices, pause_root::rd};
use ee_oracle::cpu::Cpu;
use rac_engine::{draw_gate::Row, ui::prim::Symbol};
use std::sync::Arc;

pub(super) struct Claim {
    site: &'static Site,
    ptr: u32,
    trimmed: bool,
    pub(super) edge: Option<(f32, f32)>,
    pub(super) done: bool,
    pub(super) dispatch: Option<rac_engine::ui::orbit::c09_pages::Card>,
    pub(super) parts: Arc<[Piece]>,
}

fn flush(parts: &mut Vec<Piece>, word: &mut String, hot: bool) {
    if !word.is_empty() {
        parts.push(Piece::Text(std::mem::take(word), hot));
    }
}

// Reuse the game's live keyboard/device substitution before tokenizing.
// For pad input the four face symbols remain glyphs, not ASCII labels.
pub(super) fn pieces(bytes: &[u8], keyboard: bool) -> Option<Arc<[Piece]>> {
    orbit_notices::decode(bytes, keyboard)?;
    // German T 14d0 prints [X] literally where the other banks encode Cross.
    let normalized;
    let bytes = if let Some(i) = bytes.windows(3).position(|s| s == b"[X]") {
        normalized = [&bytes[..i], &b"\x10"[..], &bytes[i + 3..]].concat();
        &normalized[..]
    } else { bytes };
    let source = keys::description(bytes, keyboard);
    let set = rac_engine::ui::GlyphSet::from_index(crate::pc_prompts::style());
    let (l1, r1) = set.shoulders();
    let (l2, r2) = set.triggers();
    let (ls, rs) = set.sticks();
    if source.len() > 440 || source.contains(&b'%') {
        return None;
    }
    let mut hot = false;
    let mut word = String::new();
    let mut out = Vec::new();
    let mut it = source.iter().copied();
    while let Some(c) = it.next() {
        match c {
            0x80 => word.push(crate::l10n::accent(it.next()?)),
            0x08..=0x0f => {
                if !word.is_empty()
                    && c == 8
                    && matches!(it.clone().next(), Some(b'.' | b',' | b'!' | b'?'))
                {
                    word.push(it.next()? as char);
                }
                if !word.is_empty() {
                    flush(&mut out, &mut word, hot);
                }
                hot = c != 8;
            }
            1 | b' ' => flush(&mut out, &mut word, hot),
            0x10..=0x19 => {
                flush(&mut out, &mut word, hot);
                out.push(match c {
                    0x10 => Piece::Pad(keys::physical_symbol(Symbol::Cross)),
                    0x11 => Piece::Pad(keys::physical_symbol(Symbol::Circle)),
                    0x12 => Piece::Pad(Symbol::Triangle),
                    0x13 => Piece::Pad(Symbol::Square),
                    _ => Piece::Key([l1, r1, l2, r2, ls, rs][(c - 0x14) as usize].into()),
                });
            }
            0x21..=0x7e => word.push(c as char),
            _ => return None,
        }
    }
    flush(&mut out, &mut word, hot);
    (!out.is_empty() && out.len() <= 96).then(|| out.into())
}

fn prepare(c: &Cpu, skin: &mut bool) -> Option<Claim> {
    let ram = &c.mem.ram;
    let level = rd(ram, LEVEL)?;
    let site = SITES
        .iter().chain(super::c09_sites::EXTRA)
        .find(|s| s.level == level && s.panel.0 == c.pc)?;
    // The same hashed caller uses s0 and a common trim while the empty panel
    // opens/closes. PAL does not issue the direct layout call in these phases.
    let phase = rd(ram, site.state)?;
    let (ra, reg) = match phase {
        1 => (site.draw - 0x4f0, 16),
        3 => (site.draw - 0x3e8, 16),
        4..=6 => (site.draw - 0x290, 17),
        7 => (site.draw + 0xcc, 16),
        _ => return None,
    };
    if c.g(31) as u32 != ra || c.g(reg) as u32 != site.state { return None; }
    if !eligible()
        || crate::pause_root::paused()
        || crate::orbit::wheel_active()
        || rd(ram, LOADER)? != 5
        || exit_flag(ram)? != 0 // [b159 P11c-1]
        || super::dialog(ram)? == 1
        || !site.caller.valid(c)
        || !site.trim.valid(c)
        || !site.layout.valid(c)
        || !nm3_hand::known(c, site.layout.0)
    {
        return None;
    }
    let (bank, n) = menu_sites::bank_for_get(ram, site.draw - 0x1364)?;
    let index = rd(ram, site.state + 0x20)?;
    if index >= n {
        return None;
    }
    let row = bank + 16 * index;
    let ptr = rd(ram, row)?;
    let id = rd(ram, row + 4)?;
    let sprite = rd(ram, row + 12)? >> 16;
    let dispatch = if matches!(id, 0x10a9 | 0x174f | 0x1164 | 0x15d3) {
        if !crate::pause_root::draw::world_only(ram) { return None; }
        let card = super::c09::tutorial(id, sprite, super::c09::raw(ram, ptr, 440)?)?;
        // A bank match alone grants only an additive surround for C196/C208.
        if !crate::retail_ui::active() && matches!(id, 0x1164 | 0x15d3) {
            *skin = true;
            return None;
        }
        Some(card)
    } else {
        // In the locked path, the live index, layout pointer and complete
        // draw transaction are the authority even for an unlisted plain tip.
        let allowed = if crate::retail_ui::active() && matches!(sprite, 0 | 0x569a) {
            true
        } else if level == 3 {
            super::coordinates::active(ram, site, id)
        } else {
            SITES.iter().any(|s| s.level == level)
                && matches!(id, 0xb3e | 0xb87 | 0x14fb | 0x14fc | 0x14d0 | 0xb40)
        };
        if !allowed || matches!(sprite, 0x1dc | 0xb0e | 0x150e | 0x166a | 0x1736) {
            return None;
        }
        None
    };
    orbit_notices::direct_tip(ram, site.layout.0, site.draw + 8, ptr)?;
    let tail = ram.get(ptr as usize..)?;
    let n = tail.iter().take(441).position(|&b| b == 0)?;
    let parts = pieces(&tail[..n], keys::keyboard())?;
    let edge = if reg == 16 {
        let half = rd(ram, site.state + 8)?;
        let width = (c.g(7) as i32).abs_diff(c.g(6) as i32);
        if !(8..=512).contains(&half) || !(16..=1024).contains(&width) || c.g(8) > 96 {
            return None;
        }
        Some(((width as f32 / (2. * half as f32)).min(1.), c.g(8) as f32 / 96.))
    } else { None };
    Some(Claim {
        edge,
        site,
        ptr,
        parts,
        dispatch,
        trimmed: false,
        done: false,
    })
}

fn owned(c: &Cpu, kind: &'static str) -> Option<u64> {
    STEP.with_borrow_mut(|s: &mut Step| {
        let field = s.field?;
        match kind {
            "orbit-tip-panel" if s.tip.is_none() && s.notice.is_none() && s.arena.is_none() => s.tip = Some(prepare(c, &mut s.skin)?),
            "orbit-tip-trim" => {
                let t = s.tip.as_mut()?;
                let (ra, reg) = if t.edge.is_some() {
                    (t.site.draw + 0x134, 16)
                } else { (t.site.draw - 0x21c, 17) };
                if t.trimmed || t.site.trim.0 != c.pc
                    || c.g(31) as u32 != ra || c.g(reg) as u32 != t.site.state
                {
                    return None;
                }
                t.trimmed = true;
                t.done = t.edge.is_some();
            }
            _ => return None,
        }
        Some(field)
    })
}

/// The layout PC already belongs to the prompt hand. Do not register a
/// competing hand. Return true only at the direct, fully reserved call.
pub(crate) fn consume(c: &Cpu) -> bool {
    STEP.with_borrow_mut(|s| {
        let Some(t) = s.tip.as_mut() else {
            return false;
        };
        if t.done
            || !t.trimmed
            || c.pc != t.site.layout.0
            || c.g(31) as u32 != t.site.draw + 8
            || c.g(6) as u32 != t.ptr
        {
            return false;
        }
        t.done = true;
        true
    })
}

pub(crate) fn register(rows: &mut Vec<Row>) {
    for s in SITES.iter().chain(super::c09_sites::EXTRA) {
        for (span, ra, kind) in [
            (s.panel, s.draw - 0x4f0, "orbit-tip-panel"),
            (s.panel, s.draw - 0x3e8, "orbit-tip-panel"),
            (s.panel, s.draw + 0xcc, "orbit-tip-panel"),
            (s.trim, s.draw + 0x134, "orbit-tip-trim"),
            (s.panel, s.draw - 0x290, "orbit-tip-panel"),
            (s.trim, s.draw - 0x21c, "orbit-tip-trim"),
        ] {
            if (s.level == 3 || super::c09_sites::EXTRA.iter().any(|e| e.level == s.level))
                && ra != s.draw - 0x290 && ra != s.draw - 0x21c { continue; }
            rows.push(Row {
                entry: span.0,
                len: span.1,
                hash: span.2,
                from: Some(ra),
                kind,
                owned,
                logic: None,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_marks_and_termination() {
        let p = pieces(b"Press \x10 or \x15 to \x0cfly\x08.", false).unwrap();
        assert!(p.iter().any(|w| matches!(w, Piece::Pad(s) if *s == keys::physical_symbol(Symbol::Cross))));
        assert!(p.iter().any(|w| matches!(w,Piece::Key(s) if s==rac_engine::ui::GlyphSet::from_index(crate::pc_prompts::style()).shoulders().1)));
        assert!(
            p.iter()
                .any(|w| matches!(w,Piece::Text(s,true) if s=="fly."))
        );
        assert!(pieces(b"\x80", false).is_none());
        assert!(pieces(b"%d", false).is_none());
    }
}
