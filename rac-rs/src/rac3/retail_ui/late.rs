//! Draw-time leaves which need their own opacity after the group is entered.
use super::{
    art,
    instruments::{Batch, float, ink, size},
    rd,
    widgets::Page,
};
use crate::kbm_prompts as keys;
use ee_oracle::cpu::Cpu;
use rac_engine::ui::{
    GlyphSet,
    accents::{Accent, Cue},
    instruments::Gauge,
    prim::Symbol,
};

// Only credit children of a successful panel or instrument read. Reuse
// within one frame invalidates the old association even when extraction fails.
pub(super) fn children(b: &mut Batch, r: &[u8], g: u32, id: u32, read: bool) {
    let owner = match id {
        0x10000 if read => Some("wallet"),
        0x20000 if read => Some("weapon"),
        0x90000 if read => Some("health"),
        0x150001 if read => Some("round"),
        0x490000 if read => Some("hull"),
        0x140000 if read => Some("countdown"),
        0x4a0000 if read => Some("terminal"),
        0x30000 if b.hud.radar.is_some() => Some("radar"),
        0x550001 | 0x550006 | 0x55000b | 0x550010 if !b.hud.rails.is_empty() => Some("boss"),
        _ => None,
    };
    let Some(list) = art::ptr(r, g + 44) else {
        return;
    };
    let Some(n) = rd(r, list + 72).filter(|n| *n <= 18) else {
        return;
    };
    for i in 0..n {
        let Some(v) = art::ptr(r, list + i * 4) else {
            continue;
        };
        b.children.retain(|&(p, _)| p != v);
        if let Some(name) = owner {
            b.children.push((v, name))
        }
    }
}

pub(super) fn graphic(c: &Cpu, b: &mut Batch, paint: u32) -> Option<()> {
    let v = c.g(4) as u32;
    if !(0x100000..0x1ffff00).contains(&v) || c.g(31) as u32 != paint.checked_sub(0x778)? {
        return None;
    }
    let r = &c.mem.ram;
    let page = Page::bind(r, paint)?;
    if page.method(v)? != 0x3970 || !page.visible(v) {
        return None;
    }
    let id = page.id(v)?;
    let art = rd(r, v + 64)?;
    let [x, y, w, h] = page.bounds(v)?;
    let alpha = page.opacity(v)?;
    let clip = float(r, v + 60)?;
    if rac_engine::draw_gate::diagnostic() {
        eprintln!(
            "ui-graphic field={} id={id:x} art={art:x} x={x} y={y} scale={w},{h} clip={clip} alpha={alpha}",
            b.pic
        );
    }
    let at = [x, y];
    match (id, art) {
        (0x73000b, 0x77) | (0x73000c, 0x76) => {
            b.accents.push(Accent::Socket {
                at,
                radius: 0.052 * h.abs(),
                edge: art == 0x76,
                alpha,
            });
        }
        (0x120022..=0x120031 | 0x120066..=0x120075, 0x7c)
        | (0x120033..=0x120042 | 0x120077..=0x120086, 0x7d) => {
            // The body and rim carry the same live duration. A zero clip
            // is a single press, including at the same spot on the lane.
            if (0.0..=1.0).contains(&clip) && clip > 0. {
                let tail = (0.408 * clip * w.abs()).min(1. - x);
                if tail > 0.001 {
                    let r = 0.020 * h.abs();
                    b.accents.push(Accent::Hold {
                        rect: [x, y - r, tail, 2. * r],
                        edge: art == 0x7d,
                        alpha,
                    });
                }
            }
            b.accents.push(Accent::Socket {
                at,
                radius: 0.029 * h.abs(),
                edge: art == 0x7d,
                alpha,
            });
        }
        (0x120088, 0x78) | (0x120089, 0x7a) | (0x12008a, 0x79) | (0x120091, 0x7b) => {
            // Centre of the board and both lit lanes come from the live panel.
            // Keep the four independent paint passes in their submitted order.
            let (ww, hh) = (0.892 * w.abs(), 0.222 * h.abs());
            let y0 = y + 0.115 * h;
            if art == 0x79 {
                // Both rows of moving prompts share this central target.
                let width = 0.097 * w.abs();
                b.boards.push(Accent::TimingWindow {
                    rect: [x - width / 2., y0 + hh * 0.064, width, hh * 0.872],
                    alpha,
                });
                return Some(());
            }
            let rect = match art {
                0x7b => [x - ww / 2., y0 + 0.004, ww, hh],
                _ => [x - ww / 2., y0, ww, hh],
            };
            b.boards.push(Accent::Strip {
                rect,
                alpha,
                edge: art == 0x78,
            });
        }
        _ => return None,
    }
    Some(())
}

fn prompt(r: &[u8], v: u32) -> Option<Cue> {
    let key = rd(r, v + 72)?;
    let (bit, symbol) = match key {
        0xed27 => (0x20, Some(Symbol::Circle)),
        0xed28 => (0x80, Some(Symbol::Square)),
        0xed29 => (0x10, Some(Symbol::Triangle)),
        0xed2a => (0x40, Some(Symbol::Cross)),
        0xed2b => {
            let angle = float(r, v + 44)?;
            let n = (angle / std::f32::consts::FRAC_PI_2).round();
            if (n * std::f32::consts::FRAC_PI_2 - angle).abs() > 0.03 {
                return None;
            }
            let i = (n as i32).rem_euclid(4) as usize;
            if !keys::keyboard() {
                return Some(Cue::Arrow(i));
            }
            ([0x1000, 0x8000, 0x4000, 0x2000][i], None)
        }
        _ => return None,
    };
    if keys::keyboard() {
        Some(Cue::Key(keys::live_name(bit)))
    } else {
        Some(Cue::Button(
            GlyphSet::from_index(crate::pc_prompts::style()).glyph(keys::physical_symbol(symbol?)),
        ))
    }
}

pub(super) fn notes(
    b: &mut Batch,
    r: &[u8],
    page: &Page<'_>,
    id: u32,
    list: u32,
    count: u32,
    table: u32,
) {
    if !matches!(id, 0x120010 | 0x120054 | 0x120093) || count > 16 {
        return;
    }
    for i in 0..count {
        let Some(v) = art::ptr(r, list + 4 * i).filter(|v| *v < 0x1ffff00) else {
            continue;
        };
        if page.method(v) != Some(0x13c8) || !page.visible(v) {
            continue;
        }
        let Some(key) = page.id(v) else { continue };
        if id == 0x120093 {
            let _ = page.symbol(b, v, table);
            continue;
        }
        if !(id - 16..id).contains(&key) {
            continue;
        }
        let (Some([x, y, w, h]), Some(alpha), Some(cue)) =
            (page.bounds(v), page.opacity(v), prompt(r, v))
        else {
            continue;
        };
        if (0.006..=0.12).contains(&w) && (0.006..=0.12).contains(&h) {
            b.cues.push(([x, y, w, h], alpha, cue));
        }
    }
}

pub(super) fn trim(c: &Cpu, b: &mut Batch) -> Option<()> {
    // 4cd14c..164 saves bottom, left, right, top across all six calls.
    // The top-left cap is the sole anchor. Later corners must not stack.
    let f = |i: usize| f32::from_bits(c.f[i]);
    let (left, right, top, bottom) = (f(26), f(25), f(24), f(27));
    if f(12) != left || f(13) != top || f(14) >= 0. {
        return None;
    }
    let [w, h] = size(&c.mem.ram)?;
    if !(1.0..=w).contains(&(right - left)) || !(1.0..=h).contains(&(bottom - top)) {
        return None;
    }
    let rect = [left / w, top / h, (right - left) / w, (bottom - top) / h];
    // Retain normalized bounds even when the frame already came from U02.
    if !b.trim.contains(&rect) { b.trim.push(rect); }
    // On a bound dialogue or notice the plate is already provided by U02.
    if !b.hud.gauges.iter().any(|g| {
        matches!(g,Gauge::Panel{rect:p,..}
        if p.iter().zip(rect).all(|(a,b)|(*a-b).abs()<0.04))
    }) {
        let alpha = ink(c.g(5) as u32).a as f32 / 255.;
        b.hud.gauges.push(Gauge::Panel {
            rect,
            opacity: alpha,
        });
    }
    Some(())
}
