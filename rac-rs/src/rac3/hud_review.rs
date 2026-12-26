//! [I] Shadow readers for the later capture join. Never cancel a PAL call.
//! Review is separate from the H03 switch. These observations are opt-in,
//! on the EE thread, and have no state that can survive finish(field).
use super::{allowed, CURRENT};
use rac_engine::ui::hud::Panel;

pub const REVIEW: bool = false;

// Candidate final submission calls. Observers always return control to PAL.
pub const OBSERVE: &[(u32,u32,u64,u32)] = &[
    (0x40fd78,0x18c,0x9f3126205aa1dcd2,0x3283b4),
    (0x40fd78,0x18c,0x9f3126205aa1dcd2,0x328ad0),
    (0x411cd8,0x970,0x83d50948d2bbf163,0x41c484),
];

fn u(r: &[u8], a: u32) -> Option<u32> {
    let i = a as usize;
    Some(u32::from_le_bytes(r.get(i..i + 4)?.try_into().ok()?))
}
fn ptr(r: &[u8], a: u32) -> Option<u32> {
    let v = u(r, a)?;
    ((0x100000..0x1fff000).contains(&v) && v & 3 == 0).then_some(v)
}
fn visible(r: &[u8], a: u32) -> Option<bool> {
    Some(u(r, a + 12)? & 1 == 1)
}
fn clip(r: &[u8], v: u32) -> Option<f32> {
    if !visible(r, v)? || u(r, v + 64)? != 0x72 {
        return None;
    }
    let c = f32::from_bits(u(r, v + 60)?);
    (0.0..=1.).contains(&c).then_some(1. - c)
}

// 23, 3a4008: left and right rails, optional ed48 count. Both displayed
// fractions are recoverable. Their actor identities still require a live look.
fn duel(r: &[u8], g: u32) -> Option<Panel> {
    if !(0x100000..0x1fff000).contains(&g) || !visible(r, g)? {
        return None;
    }
    let list = ptr(r, g + 44)?;
    if u(r, list + 72)? != 13 {
        return None;
    }
    let child = |i: u32| ptr(r, list + 4 * i);
    for (i, s) in [(4, 0xed47), (8, 0xed46), (11, 0xed48)] {
        if u(r, child(i)? + 72)? != s {
            return None;
        }
    }
    let mut p = Panel {
        alpha: 1.,
        line_alpha: [1.; 5],
        ..Default::default()
    };
    p.fill = [clip(r, child(2)?)?, clip(r, child(6)?)?];
    for i in 0..2 {
        p.lines[i] = format!("{:.0}%", 100. * p.fill[i]);
    }
    if visible(r, child(11)?)? && visible(r, child(12)?)? {
        let text = ptr(r, ptr(r, child(12)? + 44)? + 16)? as usize;
        let bytes = r.get(text..text + 8)?;
        let part = &bytes[..bytes.iter().position(|&b| b == 0)?];
        if !part.iter().all(u8::is_ascii_digit) {
            return None;
        }
        p.lines[2] = String::from_utf8_lossy(part).into_owned();
    }
    Some(p)
}

fn queue(i: usize, p: Panel) {
    if let Some((_, frame)) = super::locked(&CURRENT).as_mut() {
        frame.panels[i].get_or_insert(p);
    }
}

pub(super) fn group(r: &[u8], pc: u32, g: u32, scene: &mut rac_engine::ui::hud::Frame) {
    if REVIEW && pc == 0x501ae8 && u(r, 0x1d545c) == Some(23) {
        if let Some(p) = duel(r, g) {
            scene.panels[18].get_or_insert(p);
        }
    }
}

// 26: final x,y,w,h in the 512 x 448 PAL picture. s2==3 takes a
// separate placement branch. Do not equate every blip with a waypoint.
// 07: only the formatted line passed by 41bea8. Leave portraits, speaker,
// secondary lines, colour codes and radio timing entirely with PAL.
fn sample(r: &[u8], pc: u32, ra: u32, args: [u32; 4], s2: u32) -> Option<(usize, Panel)> {
    let mut p = Panel {
        alpha: 1.,
        line_alpha: [1.; 5],
        ..Default::default()
    };
    match (u(r, 0x1d545c)?, pc, ra) {
        (26, 0x40fd78, 0x3283b4 | 0x328ad0) => {
            let [x, y, w, h] = args;
            if x >= 512 || y >= 448 || !(1..=64).contains(&w) || !(1..=64).contains(&h) {
                return None;
            }
            let i = if ra == 0x328ad0 {
                21
            } else if s2 == 3 {
                20
            } else {
                return None;
            };
            p.anchor = [
                (x as f32 + w as f32 / 2.) / 512.,
                (y as f32 + h as f32 / 2.) / 448.,
            ];
            Some((i, p))
        }
        (7, 0x411cd8, 0x41c484) => {
            if args[2] != s2 || !(0x100000..0x1ffff00).contains(&s2) || args[3] != u32::MAX {
                return None;
            }
            let bytes = r.get(s2 as usize..s2 as usize + 144)?;
            let text = &bytes[..bytes.iter().position(|&b| b == 0)?];
            let mut rows = text.split(|&b| b == 1);
            for row in &mut p.lines[..3] {
                let Some(line) = rows.next() else {
                    break;
                };
                // [b159 P12c-1] accented letters: 0x80 + a code byte
                let (mut s, mut it) = (String::new(), line.iter().copied());
                while let Some(b) = it.next() {
                    s.push(match b { 32..=126 => char::from(b), 0x80 => crate::l10n::letter(it.next()?), _ => return None });
                }
                if s.is_empty() || s.chars().count() > 54 {
                    return None;
                }
                *row = s;
            }
            if rows.next().is_some() {
                return None;
            }
            p.anchor = [0.5, 0.78];
            Some((19, p))
        }
        _ => None,
    }
}

/// Observe BEFORE the original routine. No return value can signal a skip.
pub fn observe(r: &[u8], pc: u32, ra: u32, args: [u32; 4], s2: u32) {
    if !REVIEW || !allowed() {
        return;
    }
    if let Some((i, p)) = sample(r, pc, ra, args, s2) {
        queue(i, p);
    }
}

// 41d9f0 fills eight 1c-byte records using one of two rings. Validate
// the whole row. A stale ring or a mismatched model must never win over
// the latched Triangle, equip-on-release and analog selection paths.
fn ring(r: &[u8], outer: bool) -> Option<()> {
    for k in 0..8 {
        let v = u(r, 0x1d4c60 + if outer { 32 } else { 0 } + 4 * k)?;
        let row = 0x2e7c40 + k * 28;
        if v >= 0xa0 || u(r, row + 24)? != v {
            return None;
        }
        let current = *r.get(0x1425c0 + v as usize)? as u32;
        if u(r, row)? != u(r, 0x2c72c0 + 240 * current + 56)? & 65535 {
            return None;
        }
    }
    Some(())
}

/// Candidate 07 wheel paint. Feed the original Orbit inventory compositor
/// only on the already-latched open path. It owns release and closure.
pub fn wheel(r: &[u8], pc: u32, latched: bool, outer: bool) {
    if REVIEW
        && latched
        && pc == 0x41f310
        && u(r, 0x1d545c) == Some(7)
        && crate::modern2_style::style() == crate::modern2_style::Style::Modern3
        && !crate::debug_keys::hidden()
        && !crate::pause_root::paused()
        && ring(r, outer).is_some()
    {
        crate::orbit::wheel_open(r, true, outer);
    }
}
