//! C07. Owned PAL surfaces. A string lookup alone never opens a page.
//! The source owner prepares a replacement before skipping a draw and
//! publishes the token only if that exact source was actually withdrawn.
use crate::{host::owner, kbm_prompts, l10n, menu_sites, orbit, pause_root};
use rac_engine::{
    ui::{
        self,
        font::FontMeasure,
        kit::{skin2 as k, text},
        orbit::paint,
        prim::{Align, FontRole, Prim, Rect},
    },
    viewer::Gpu,
};
use std::sync::{Arc, Mutex};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Kind {
    Tip,
    Loading,
    Checkpoint,
    Award,
    Information,
    CardProgress,
}
#[derive(Clone, Debug)]
pub(crate) struct Surface {
    kind: Kind,
    copy: Arc<str>,
}

// Key by the *queued* FieldIn number. No latest-frame guess or lagged fallback.
const N: usize = 64;
struct Entry {
    field: u64,
    page: Surface,
}
static HISTORY: Mutex<[Option<Entry>; N]> = Mutex::new([const { None }; N]);

fn enabled() -> bool {
    orbit::enabled()
        && !ui::gpu::refused()
        && !ui::is_open()
        && !rac_engine::achievements::is_open()
        && !crate::omni_pc::modal()
}

pub(crate) fn decode(bytes: &[u8], keyboard: bool) -> Option<String> {
    if let Some(copy)=crate::pc_save::copy(bytes) { return Some(copy); }
    let source = kbm_prompts::description(bytes, keyboard);
    let mut out = String::new();
    let mut iter = source.iter().copied();
    while let Some(c) = iter.next() {
        match c {
            0x80 => {
                out.push(l10n::letter(iter.next()?)); // [b159 P12c-1] an unknown letter is a gap, not "no text"
            }
            0x01 => out.push(' '),
            0x08..=0x0f => {} // colour run; no modification to guest bytes
            0x10..=0x19 => {
                let name = [
                    "[X]",
                    "[O]",
                    "[Triangle]",
                    "[Square]",
                    "[L1]",
                    "[R1]",
                    "[L2]",
                    "[R2]",
                    "[L]",
                    "[R]",
                ][(c - 0x10) as usize];
                out.push(' ');
                out.push_str(name);
                out.push(' ');
            }
            0x20..=0x7e => out.push(c as char),
            _ => return None,
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // A runtime argument must be supplied by the owning formatter, never guessed.
    if out.is_empty() || out.len() > 1023 || out.contains("%d") || out.contains("%s") {
        return None;
    }
    Some(out)
}

fn read(ram: &[u8], ptr: u32, kind: Kind) -> Option<Surface> {
    if ptr < 0x10_0000 {
        return None;
    }
    let tail = ram.get(ptr as usize..)?;
    let n = tail.iter().take(1024).position(|&b| b == 0)?;
    let copy = decode(&tail[..n], kbm_prompts::keyboard())?;
    Some(Surface {
        kind,
        copy: copy.into(),
    })
}

/// Feed only direct layout calls validated by tips::from_tip, never the
/// measurement wrapper. Check the original a2 before any key-name substitution.
pub(crate) fn direct_tip(ram: &[u8], pc: u32, ret: u32, ptr: u32) -> Option<Surface> {
    if !enabled()
        || !kbm_prompts::tips::from_tip(ram, pc, ret)
        || pause_root::rd(ram, ret.checked_sub(40)?)? != 0x0240_302d
        || pause_root::rd(ram, ret.checked_sub(12)?)? != 0x0008_4438
    {
        return None;
    }
    // Derive get-string from the direct caller, not from a fixed level address.
    let get = ret.checked_sub(0x136c)?;
    let (bank, n) = menu_sites::bank_for_get(ram, get)?;
    // The title or an arbitrary heap pointer must not acquire this route.
    let table = ram.get(bank as usize..(bank + 16 * n) as usize)?;
    if !table
        .chunks_exact(16)
        .any(|row| row[..4] == ptr.to_le_bytes())
    {
        return None;
    }
    read(ram, ptr, Kind::Tip)
}

fn kind(id: u32) -> Option<Kind> {
    Some(match id {
        0x1a5a => Kind::Loading,
        0x25a => Kind::Checkpoint,
        0x1ad
        | 0x1ae
        | 0x1b8
        | 0x1bc
        | 0x1754
        | 0x1755
        | 0x17f4..=0x17f6
        | 0x1b90
        => Kind::CardProgress,
        0x2b8
        | 0x58b
        | 0x58c
        | 0x8d3
        | 0x8d4
        | 0x6c6
        | 0x728..=0x72a
        | 0xae0..=0xaf7
        | 0xb40
        | 0xb7e
        | 0xc55
        | 0xc75
        | 0x1164
        | 0x12a7..=0x12b5
        | 0x14eb
        | 0x16a4
        | 0x174f
        | 0x17f9
        | 0x1a5d
        | 0x1a5e => Kind::Award,
        0xb3e | 0x14fb | 0x10a9 | 0x15d3 => Kind::Tip,
        0x15c7 | 0x8cd | 0x8cf | 0xf03 | 0xa22 | 0x1b9..=0x1bb => Kind::Information,
        _ => return None,
    })
}

/// The caller must own a complete, passive draw. Never call at text lookup,
/// while measuring, for a choice, or for a fragment of a larger widget.
pub(crate) fn bank_surface(ram: &[u8], root: u32, index: u32, ptr: u32) -> Option<Surface> {
    if !enabled() {
        return None;
    }
    let (bank, n) = menu_sites::text_bank(ram, root)?;
    if index >= n {
        return None;
    }
    let row = bank + 16 * index;
    if pause_root::rd(ram, row)? != ptr {
        return None;
    }
    let id = pause_root::rd(ram, row + 4)?;
    read(ram, ptr, kind(id)?)
}

thread_local! {
    static ACCEPTED: std::cell::RefCell<Option<Surface>> = const { std::cell::RefCell::new(None) };
    static TIP: std::cell::RefCell<Option<(u32, Surface)>> = const { std::cell::RefCell::new(None) };
}

/// Capture before keyboard substitution. This is observation only. The
/// layout hand must still run normally and return its retail result.
pub(crate) fn observe_tip(ram: &[u8], pc: u32, ret: u32, ptr: u32) {
    if let Some(page) = direct_tip(ram, pc, ret, ptr) {
        TIP.with_borrow_mut(|slot| *slot = Some((ptr, page)));
    }
}

/// Call inside the source owner's all-or-nothing draw decision. A different
/// pointer, measurement, missed field or absent candidate cannot own a frame.
pub(crate) fn accept_tip(original_a2: u32) -> bool {
    TIP.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|(ptr, _)| *ptr != original_a2) {
            return false;
        }
        slot.take().is_some_and(|(_, page)| accept(page))
    })
}

/// The suppression owner calls this on the game thread only after committing
/// to replace the entire group. If another group won, keep the other draw.
pub(crate) fn accept(page: Surface) -> bool {
    ACCEPTED.with_borrow_mut(|slot| {
        if slot.is_some() || !enabled() {
            return false;
        }
        *slot = Some(page);
        true
    })
}

pub(crate) fn finish_field(field: u64) {
    TIP.with_borrow_mut(|slot| *slot = None);
    publish(field, ACCEPTED.with_borrow_mut(Option::take));
}

/// One winning surface from this game's frame, or None if retail retained it.
/// Call before handing the matching FieldIn to the renderer.
pub(crate) fn publish(field: u64, replaced: Option<Surface>) {
    let mut history = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    if rac_engine::serve::first(field) <= 1 {
        history.fill_with(|| None);
    }
    history[field as usize % N] = replaced.map(|page| Entry { field, page });
}

fn picture(field: u64) -> Option<Surface> {
    let history = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    history[field as usize % N]
        .as_ref()
        .filter(|e| e.field == field)
        .map(|e| e.page.clone())
}

fn panel(page: &Surface) -> Vec<Prim> {
    let mut out = Vec::new();
    let (width, bottom, mark) = match page.kind {
        Kind::Tip => (984., 646., "i"),
        Kind::Loading => (562., 604., ""),
        Kind::Checkpoint => (566., 586., ""),
        Kind::Award => (832., 586., "+"),
        Kind::Information => (888., 514., "i"),
        Kind::CardProgress => (956., 508., ""),
    };
    let area = width - 168.;
    let mut size = 25.;
    let lines = loop {
        let v = text::wrap(&FontMeasure, FontRole::SemiBold, size, &page.copy, area);
        if v.len() <= 6 || size <= 16. {
            break v;
        }
        size -= 1.;
    };
    let height = (size * 1.28 * lines.len() as f32 + 54.).clamp(112., 362.);
    let rect = Rect::new(640. - width * 0.5, bottom - height, width, height);
    paint::glass(&mut out, rect);
    let cx = rect.x + 66.;
    let cy = rect.y + height * 0.5;
    k::chamfer(
        &mut out,
        Rect::new(cx - 31., cy - 31., 62., 62.),
        16.,
        paint::INK,
        paint::INK,
        Some((2., paint::ICE)),
        Some((paint::ICE.tint(0.25), 6.)),
    );
    if mark.is_empty() {
        let icon = if page.kind == Kind::CardProgress {
            1
        } else {
            3
        };
        paint::symbol(&mut out, cx, cy, 34., icon, paint::GOLD);
    } else {
        paint::label(&mut out, cx, cy, 48., 38., paint::GOLD, Align::Center, mark);
    }
    let step = (size * 1.28).min((height - 34.) / lines.len().max(1) as f32);
    let colour = if page.kind == Kind::Award {
        paint::GOLD
    } else {
        paint::WHITE
    };
    for (i, s) in lines.iter().enumerate() {
        let y = cy + (i as f32 - (lines.len() as f32 - 1.) * 0.5) * step;
        k::text(
            &mut out,
            rect.x + 133.,
            y,
            FontRole::SemiBold,
            size.min(step * 0.88),
            colour,
            Align::Left,
            area,
            0.,
            s,
        );
    }
    out
}

/// Called after orbit::finish. A tip never creates a modal page, steals
/// pointer ownership, darkens gameplay, or removes a retail HUD texture.
pub(crate) fn draw(g: &mut Gpu, field: u64, movie: bool, held: bool) -> bool {
    if movie
        || held
        || !enabled()
        || owner::current().captures_pointer()
        || g.ui_gpu.orbit.scheduled()
        || g.ui_gpu.scene().is_some_and(|s| !s.is_empty())
    {
        return false;
    }
    let Some(page) = picture(field) else {
        return false;
    };
    if pause_root::paused() && page.kind != Kind::CardProgress {
        return false;
    }
    g.ui_gpu.set_scene(panel(&page));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_field_or_nothing() {
        let s = Surface {
            kind: Kind::Tip,
            copy: "QuickSelect".into(),
        };
        publish(1, Some(s.clone()));
        publish(2, None);
        assert!(picture(1).is_some());
        assert!(picture(2).is_none());
        assert!(picture(65).is_none());
        publish(65, Some(s));
        assert!(picture(1).is_none());
    }
    #[test]
    fn preserve_pal_text_and_controls() {
        assert_eq!(
            decode(
                b"Put the gear you like best on the \x0cQuickSelect\x08 ring first.",
                false
            )
            .as_deref(),
            Some("Put the gear you like best on the QuickSelect ring first.")
        );
        assert_eq!(
            decode(b"Hold \x15 to", false).as_deref(),
            Some("Hold [R1] to")
        );
        assert!(decode(b"Name \x80", false).is_none());
        assert!(decode(b"Sell %d", false).is_none());
        for id in [0x1a3, 0x1a9, 0x166b, 0x139c, 0x15cb] {
            assert!(kind(id).is_none());
        }
    }
}
