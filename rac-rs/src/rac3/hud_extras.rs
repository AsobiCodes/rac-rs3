//! Additional PAL paint readers. See our notes for entry points and confidence.
//! Included in native_hud_values so that all widget/table checks stay identical.
use super::super::sites;
use super::{checked, word, Widgets};
use rac_engine::ui::hud::Panel;

fn panel(alpha: f32) -> Panel {
    Panel {
        alpha,
        line_alpha: [alpha; 5],
        ..Default::default()
    }
}

// PAL markup 08..0f changes colour, 10..13 are face buttons. A keyboard
// binding may already have been expanded by kbm_prompts. Preserve it as is.
// Reject unsupported code pages, symbols, lengths and line breaks atomically.
fn run(ram: &[u8], addr: u32, p: &mut Panel) -> Option<String> {
    let i = checked_byte(addr)?;
    // A keyboard's prompt stands in the game already spelled out ("F Tractor Beam"): read what it was made from.
    let bytes = crate::kbm_prompts::prompt_original(ram, addr).unwrap_or(&[]);
    let bytes = if bytes.is_empty() || bytes.len() > 128 { ram.get(i..i + 128)? } else { bytes };
    let mut text = String::new();
    let mut it = bytes[..bytes.iter().position(|&b| b == 0).or((bytes.len() < 128).then_some(bytes.len()))?].iter().copied();
    while let Some(b) = it.next() {
        match b {
            0x80 => text.push(crate::l10n::letter(it.next()?)), // [b159 P12c-1] accented letters
            8..=15 => (),
            16..=19 => {
                use rac_engine::ui::{GlyphSet, prim::Symbol};
                // Only a leading binding is supported by this compact banner.
                if !text.trim().is_empty() || p.button.is_some() || p.keycap.is_some() { return None; }
                let index = (b - 16) as usize;
                if crate::kbm_prompts::keyboard() {
                    let key = crate::kbm_prompts::live_name([0x40, 0x20, 0x10, 0x80][index]);
                    if key.trim().is_empty() || key.len() > 16 { return None; }
                    p.keycap = Some(key);
                } else {
                    let face = [Symbol::Cross, Symbol::Circle, Symbol::Triangle, Symbol::Square][index];
                    let glyphs = GlyphSet::from_index(crate::pc_prompts::style());
                    p.button = Some(glyphs.glyph(crate::kbm_prompts::physical_symbol(face)));
                }
            }
            32..=126 => text.push(char::from(b)),
            _ => return None,
        }
    }
    // A copy of such a text has no original: the key's name is its first word.
    if p.button.is_none() && p.keycap.is_none() && crate::kbm_prompts::keyboard() {
        let keys = [0x40, 0x20, 0x10, 0x80].map(crate::kbm_prompts::live_name);
        if let Some((key, rest)) = leading_key(&text, &keys) { (p.keycap, text) = (Some(key), rest); }
    }
    (!text.trim().is_empty() && text.chars().count() <= 54).then_some(text)
}

fn leading_key(text: &str, keys: &[String]) -> Option<(String, String)> {
    let text = text.trim_start();
    let key = keys.iter().filter(|k| !k.trim().is_empty() && k.len() <= 16)
        .filter(|k| text.strip_prefix(k.as_str()).is_some_and(|r| r.starts_with(' ') && !r.trim().is_empty()))
        .max_by_key(|k| k.len())?;
    Some((key.clone(), text[key.len()..].trim_start().to_owned()))
}

#[cfg(test)]
#[test]
fn the_key_at_the_start_of_a_prompt_gets_its_cap() {
    let keys = ["Space", "E", "F", ""].map(String::from);
    assert_eq!(leading_key("F Tractor Beam", &keys), Some(("F".into(), "Tractor Beam".into())));
    assert_eq!(leading_key("Fire at will", &keys), None);
    assert_eq!(leading_key("Space", &keys), None);
}

fn checked_byte(a: u32) -> Option<usize> {
    (0x100000..0x2000000).contains(&a).then_some(a as usize)
}

// 03 4bcb08 tests *box[1] and mode before calling 4bc4c8. This leaf
// draws the bracket and BOTH text loops. Never intercept the setter/tick.
pub(crate) fn message(ram: &[u8], pc: u32, b: u32) -> Option<(usize, Panel)> {
    let level = word(ram, 0x1d545c)?;
    if !sites::MESSAGE
        .iter()
        .any(|&(lv, x, _)| lv == level && x == pc)
    {
        return None;
    }
    let heap = crate::orbit_passage::message_heap(level)?;
    let base = checked(word(ram, heap)?)?.checked_add(0x1fca8 + 0x4610)?;
    let offset = checked(b)?.checked_sub(base)?;
    if offset % 0x230 != 0 || offset > 4 * 0x230 {
        return None;
    }
    let slot = (offset / 0x230) as usize;
    let ptr = |i| checked(word(ram, b + i)?);
    let at = ptr(0)?;
    let x = f32::from_bits(word(ram, at)?);
    let y = f32::from_bits(word(ram, at + 4)?);
    let show = f32::from_bits(word(ram, ptr(4)?)?);
    let rows = word(ram, b + 0x190)? as usize;
    if !(0.0..=1.).contains(&show)
        || show == 0.
        || word(ram, b + 0x1a8)? != 0
        || word(ram, b + 0x1a4)? > 1
        || !(1..=3).contains(&rows)
        || !(240.0..=272.).contains(&x)
        || !(55.0..=390.).contains(&y)
    {
        return None;
    }
    let alpha = (word(ram, ptr(12)?)? >> 24) as f32 / 128.;
    if !(0.0..=1.).contains(&alpha) || alpha == 0. {
        return None;
    }
    let mut p = panel(alpha);
    p.anchor = [x / 512., y / 448.];
    for i in 0..rows {
        let start = word(ram, b + 0x1b8 + i as u32 * 4)?;
        if !(b + 0x88..b + 0x188).contains(&start) {
            return None;
        }
        let n = (b + 0x188 - start) as usize;
        if !ram.get(start as usize..start as usize + n)?.contains(&0) { return None; }
        let line = run(ram, start, &mut p)?;
        p.lines[i] = line.trim().to_owned();
        if p.lines[i].contains("%s") || p.lines[i].contains("%d") { return None; }
    }
    if rac_engine::draw_gate::diagnostic() {
        eprintln!("prompt42 button={:?} key={:?} slot={slot} xy={x},{y} alpha={alpha} lines={:?}", p.button, p.keycap, p.lines);
    }
    Some((6 + slot, p))
}

const G: u32 = 0x3970;
const S: u32 = 0x13c8;
const T: u32 = 0x1c08;
const MULTI: u32 = 0x28c0;

impl Widgets<'_> {
    // Exact shape and order, including parents. The active hash table also
    // contains dead aliases, so never reverse a null pointer to get an ID.
    fn ordered(&self, group: u32, ids: &[u32]) -> Option<[u32; 16]> {
        let list = self.ptr(group + 44)?;
        if ids.len() > 16 || word(self.ram, list + 72)? as usize != ids.len() {
            return None;
        }
        let mut c = [0; 16];
        for (i, &id) in ids.iter().enumerate() {
            let v = self.ptr(list + 4 * i as u32)?;
            if self.kind(v)? != id {
                return None;
            }
            c[i] = v;
        }
        Some(c)
    }

    fn cannon(&self, g: u32) -> Option<Panel> {
        let c = self.ordered(
            g,
            &[
                0x4a0002, 0x4a0001, 0x4a0004, 0x4a0003, 0x4a0005, 0x4a0006, 0x4a0007, 0x4a0008,
                0x4a0009, 0x4a000a, 0x4a000b, 0x4a000c, 0x4a000f, 0x4a0010, 0x4a000e,
            ],
        )?;
        let mut p = panel(1.);
        for (i, &v) in c[..15].iter().enumerate() {
            if self.visible(v)? != (i < 9) {
                return None;
            }
            if i >= 9 {
                continue;
            }
            if i < 4 {
                if self.class(v)? != G {
                    return None;
                }
                continue;
            }
            if self.class(v)? != MULTI {
                return None;
            }
            let data = self.ptr(v + 44)?;
            let text = word(self.ram, data + 16)?;
            let mut line = run(self.ram, text, &mut p)?;
            // These three rows always begin with their key, also one that was bound otherwise when the text was made.
            if matches!(i, 4 | 5 | 8) && p.button.is_none() && p.keycap.is_none() && crate::kbm_prompts::keyboard()
                && let Some((key, rest)) = line.trim().split_once(' ').filter(|(k, _)| k.len() == 1) {
                (p.keycap, line) = (Some(key.to_owned()), rest.to_owned());
            }
            // Each action owns one leading binding. Do not let the first
            // key consume the next one or reject the whole live panel.
            use rac_engine::ui::retail_text::Span;
            let binding = p.button.take().map(Span::Pad)
                .or_else(|| p.keycap.take().map(Span::Key));
            match i {
                4 | 5 => p.actions[i - 4] = binding,
                8 => p.actions[2] = binding,
                _ if binding.is_some() => return None,
                _ => {}
            }
            p.lines[i - 4] = line.trim().to_owned();
            if p.lines[i - 4].len() > 26 {
                return None;
            }
            p.line_alpha[i - 4] = ((word(self.ram, data + 52)? >> 24) as f32 / 128.).min(1.);
        }
        for label in &p.lines[2..4] {
            let (a, b) = label.split_whitespace().last()?.split_once('/')?;
            a.parse::<u32>().ok()?;
            b.parse::<u32>().ok()?;
        }
        Some(p)
    }

    fn radar(&self, g: u32) -> Option<Panel> {
        let c = self.ordered(g, &[0x30002, 0x30001, 0x30003])?;
        for (i, &v) in c[..3].iter().enumerate() {
            if !self.visible(v)?
                || self.class(v)? != G
                || word(self.ram, v + 64)? != [0x30, 0x2f, 0x31][i]
                || word(self.ram, v + 56)? >> 24 != 51
            {
                return None;
            }
            for (j, want) in [0.865, 0.84, 1.75, 1.75].into_iter().enumerate() {
                if (self.value(v + 16 + j as u32 * 4)? - want).abs() > 0.0001 {
                    return None;
                }
            }
        }
        let mut p = panel(1.);
        p.anchor = [self.value(c[0] + 16)?, self.value(c[0] + 20)?];
        Some(p)
    }

    // 26 3ba010, 3ba578 (01 3b4840, 3b4d80 and seven more maps): either C0-C4 or the actor loop, with a
    // distinct literal zero path. Never count the arena's timer sprites.
    fn remaining(&self, g: u32) -> Option<Panel> {
        let c = self.ordered(
            g,
            &[
                0x140002, 0x140001, 0x140003, 0x140004, 0x140005, 0x140006, 0x140007,
            ],
        )?;
        for (i, &v) in c[..7].iter().enumerate() {
            if !self.visible(v)? || self.class(v)? != [G, G, S, T, S, S, T][i] {
                return None;
            }
        }
        if word(self.ram, c[2] + 72)? != 0xec5a || word(self.ram, c[5] + 72)? != 0xed55 {
            return None;
        }
        let mut p = self.panel(c[3], 128.)?;
        let time = self.text(c[3])?;
        let (time, secs) = super::round::clock(&time)?;
        p.lines[0] = time;
        p.warning = super::round::urgent(secs, self.field);
        p.lines[1] = self.text(c[6])?;
        p.lines[1].parse::<u16>().ok()?;
        p.lines[2] = crate::l10n::word(&["LEFT", "RESTE", "\u{dc}BRIG", "QUEDAN", "RIMASTI"]);
        p.line_alpha[1] = ((self.text_colour(c[6])? >> 24) as f32 / 128.).min(1.);
        Some(p)
    }

    fn comic(&self, g: u32, id: u32) -> Option<(usize, Panel)> {
        let mut p;
        if id == 0x100039 {
            let c = self.ordered(g, &[0x10003c, 0x10003b, 0x10003a, 0x10003d])?;
            for (i, &v) in c[..3].iter().enumerate() {
                if !self.visible(v)?
                    || self.class(v)? != S
                    || word(self.ram, v + 72)? != [0xed89, 0xed8a, 0xed8a][i]
                {
                    return None;
                }
            }
            p = self.panel(c[3], 128.)?;
            p.lines[0] = self.text(c[3])?;
            let (m, s) = p.lines[0].split_once(':')?;
            if m.parse::<u16>().is_err() || s.len() != 2 || s.parse::<u8>().ok()? > 59 {
                return None;
            }
            return Some((14, p));
        }
        let c = self.ordered(
            g,
            &[
                0x10001b, 0x10001c, 0x10001f, 0x10001d, 0x10001e, 0x100020, 0x100021, 0x100022,
            ],
        )?;
        for (i, &v) in c[..6].iter().enumerate() {
            if self.class(v)? != S
                || !self.visible(v)?
                || word(self.ram, v + 72)? != [0xed82, 0xed81, 0xed89, 0xed84, 0xed84, 0xed83][i]
            {
                return None;
            }
        }
        let now = self.text(c[6])?;
        let cap = self.text(c[7])?;
        let limit = cap.parse::<u16>().ok()?;
        if limit == 0 || now.parse::<u16>().ok()? > limit {
            return None;
        }
        // One combined label cannot reproduce two independently fading runs.
        let alpha = self.text_colour(c[6])? >> 24;
        if alpha == 0 || alpha > 128 || self.text_colour(c[7])? >> 24 != alpha {
            return None;
        }
        p = panel(alpha as f32 / 128.);
        p.lines[0] = format!("{now} / {cap}");
        p.lines[1] = crate::l10n::word(&["TOKENS", "JETONS", "MARKEN", "FICHAS", "GETTONI"]);
        Some((15, p))
    }
}

// 07 47b398. Replace the fill graphic alone. The palette-indexed ed59
// portrait, independent animation, backing, phase/name and other slots stay PAL.
pub(crate) fn boss(ram: &[u8], pc: u32, v: u32, gp: u32, field: u64) -> Option<(usize, Panel)> {
    let lv = word(ram, 0x1d545c)?;
    if !sites::GRAPHIC
        .iter()
        .any(|&(l, a, _, _)| l == lv && pc == a)
    {
        return None;
    }
    let w = Widgets {
        ram,
        paint: pc - G,
        gp: checked(gp)?,
        field,
    };
    checked(v)?;
    if w.class(v)? != G || !w.visible(v)? || word(ram, v + 64)? != 0x72 {
        return None;
    }
    let slot = match w.kind(v)? {
        0x550004 => 0,
        0x55000e => 2,
        _ => return None,
    };
    let full = w.value(gp - 0x47c8 + slot * 4)?;
    let face = word(ram, gp - 0x47d8 + slot * 4)?;
    if (w.value(gp - 0x48a0)? - 0.855).abs() > 0.001 {
        return None;
    }
    if !matches!((lv, slot, face), (7, 0, 2) | (7, 2, 3) | (20, 0, 5))
        || !(0.0..=1.).contains(&full)
        || (w.value(v + 60)? + full - 1.).abs() > 0.0001
    {
        return None;
    }
    let mut p = panel((word(ram, v + 56)? >> 24) as f32 / 128.);
    p.anchor = [w.value(v + 16)?, w.value(v + 20)?];
    let expected = if slot == 0 {
        [0.78, 0.92]
    } else {
        [0.715, 0.84]
    };
    if p.anchor
        .into_iter()
        .zip(expected)
        .any(|(a, b)| (a - b).abs() > 0.0001)
    {
        return None;
    }
    p.fill[0] = full;
    p.lines[0] = format!(
        "{}%",
        if full == 0. {
            0
        } else if full == 1. {
            100
        } else {
            (full * 100.).round().clamp(1., 99.) as u32
        }
    );
    Some((16 + slot as usize / 2, p))
}

pub(super) fn group(w: &Widgets<'_>, v: u32, id: u32) -> Option<(usize, Panel)> {
    let level = word(w.ram, 0x1d545c)?;
    match id {
        0x4a0000 if matches!(level, 3 | 5 | 8 | 13 | 22 | 24) => Some((11, w.cannon(v)?)),
        0x30000 if matches!(level, 4 | 26) => Some((12, w.radar(v)?)),
        // The same routine on all maps with missions (native_hud_values.rs, countdown).
        0x140000 => Some((13, w.remaining(v)?)),
        0x100039 | 0x10001a
            if sites::COMIC
                .iter()
                .any(|&(lv, a, _)| level == lv && a == w.paint) =>
        {
            w.comic(v, id)
        }
        _ => None,
    }
}
