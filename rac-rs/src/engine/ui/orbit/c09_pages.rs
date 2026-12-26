//! C09. Geometry is committed before the draw gate grants ownership.
//! No truncation, guessed symbols, translated constants or timed display.
use super::{
    paint::{self, GOLD, ICE, INK, WHITE},
    passage::Piece,
};
use crate::ui::{
    font::FontMeasure,
    kit::{skin2 as k, text::TextMeasure},
    prim::{Align, FontRole, Prim, Rect, Rgba},
};
use std::sync::Arc;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Brief,
    Win,
    Loss,
    Pickup,
    Unlock,
    Guide,
    Hacker,
}
#[derive(Clone)]
pub struct Card {
    style: Style,
    lines: Arc<[Line]>,
    x: f32,
    w: f32,
    h: f32,
    y: f32,
}
struct Line {
    items: Vec<(Piece, f32)>,
    width: f32,
    px: f32,
    cy: f32,
}

fn measure(p: &Piece, px: f32) -> f32 {
    match p {
        Piece::Text(t, _) => FontMeasure.width(FontRole::SemiBold, px, t),
        Piece::Key(t) => FontMeasure.width(FontRole::SemiBold, px, t) + 20.,
        Piece::Pad(_) => px + 9.,
    }
}
fn wrap(
    parts: &[Arc<[Piece]>],
    style: Style,
    limit: f32,
    base: f32,
) -> Option<(Vec<Line>, f32, f32)> {
    let mut lines = vec![];
    let mut cy = 0.;
    let mut width = 0.0f32;
    for (i, para) in parts.iter().enumerate() {
        let px = if i > 0 { (base * 0.76).max(16.) } else { base };
        let space = FontMeasure.width(FontRole::SemiBold, px, " ");
        if i > 0 {
            cy += 10.
        }
        let pitch = px + 13.;
        let new = |cy| Line {
            items: vec![],
            width: 0.,
            px,
            cy: cy + pitch * 0.5,
        };
        let mut row = new(cy);
        for p in para.iter() {
            let w = measure(p, px);
            if !w.is_finite() || w > limit {
                return None;
            }
            if row.width > 0. && row.width + space + w > limit {
                lines.push(row);
                cy += pitch;
                row = new(cy);
            }
            if row.width > 0. {
                row.width += space
            }
            row.items.push((p.clone(), w));
            row.width += w;
            width = width.max(row.width);
        }
        lines.push(row);
        cy += pitch;
    }
    let max = match style {
        Style::Hacker => 260.,
        Style::Pickup | Style::Unlock => 245.,
        _ => 435.,
    };
    (cy <= max).then_some((lines, width, cy))
}
impl Card {
    pub fn fit(style: Style, parts: Vec<Arc<[Piece]>>) -> Option<Self> {
        if parts.is_empty() || parts.iter().any(|a| a.is_empty()) {
            return None;
        }
        let (base, limit) = match style {
            Style::Win | Style::Loss => (37, 782.),
            Style::Brief => (27, 810.),
            Style::Guide | Style::Hacker => (25, 790.),
            _ => (29, 766.),
        };
        for size in (16..=base).rev() {
            let Some((lines, width, height)) = wrap(&parts, style, limit, size as f32) else {
                continue;
            };
            let w = (width + 104.).max(432.);
            let h = (height + 68.).max(122.);
            let (x, y) = match style {
                Style::Guide => (640., 626. - h * 0.5),
                Style::Hacker => (750., 626. - h * 0.5),
                Style::Pickup | Style::Unlock => (640., 202.),
                _ => (640., 346.),
            };
            return Some(Self {
                style,
                lines: lines.into(),
                x,
                w,
                h,
                y,
            });
        }
        None
    }
}
fn bar(out: &mut Vec<Prim>, r: Rect, c: Rgba) {
    out.push(Prim::RRect {
        rect: r,
        radius: r.w.min(r.h) * 0.5,
        fill: c,
        border: None,
    });
}

// Twin opposing arcs and a short central stroke. No extra in-game copy.
fn crest(out: &mut Vec<Prim>, x: f32, y: f32, c: Rgba) {
    k::chamfer(
        out,
        Rect::new(x - 29., y - 20., 58., 40.),
        11.,
        INK,
        INK,
        Some((1.5, c)),
        Some((c.tint(0.24), 6.)),
    );
    for j in -2..=2i32 {
        let h = 18. - j.abs() as f32 * 6.;
        bar(
            out,
            Rect::new(x + j as f32 * 6. - 1.6, y - h / 2., 3.2, h),
            if j == 0 { WHITE } else { c },
        );
    }
    for sign in [-1., 1.] {
        for i in 0..3 {
            let w = 16. - i as f32 * 4.;
            bar(
                out,
                Rect::new(x + sign * (46. + i as f32 * 18.) - w / 2., y - 1.6, w, 3.2),
                c.tint(1. - i as f32 * 0.24),
            );
        }
    }
}
pub fn draw(card: &Card, glyphs: crate::ui::GlyphSet) -> Vec<Prim> {
    let mut out = Vec::new();
    let left = card.x - card.w / 2.;
    let top = card.y - card.h / 2.;
    let accent = match card.style {
        Style::Loss => Rgba::rgb(0xff937d),
        Style::Win | Style::Pickup | Style::Unlock => GOLD,
        _ => ICE,
    };
    paint::glass(&mut out, Rect::new(left, top, card.w, card.h));
    crest(&mut out, card.x, top, accent);
    for sign in [-1., 1.] {
        let x = card.x + sign * (card.w / 2. - 10.);
        k::glow_bar(
            &mut out,
            Rect::new(x - 1., card.y - 13., 2., 26.),
            accent,
            4.,
        );
    }
    let last = card.lines.last().expect("nonempty measured card");
    let origin = card.y - (last.cy + (last.px + 13.) / 2.) / 2. + 5.;
    for line in card.lines.iter() {
        let y = origin + line.cy;
        let px = line.px;
        let mut x = card.x - line.width / 2.;
        for (part, w) in &line.items {
            let w = *w;
            match part {
                Piece::Text(t, hot) => k::text(
                    &mut out,
                    x,
                    y,
                    FontRole::SemiBold,
                    px,
                    if *hot { ICE } else { WHITE },
                    Align::Left,
                    w + 1.,
                    0.,
                    t,
                ),
                Piece::Pad(s) => out.push(Prim::Glyph {
                    rect: Rect::new(x, y - w / 2., w, w),
                    kind: glyphs.glyph(*s),
                    colour: GOLD,
                }),
                Piece::Key(t) => {
                    k::chamfer(
                        &mut out,
                        Rect::new(x, y - px * 0.5 - 3., w, px + 6.),
                        5.,
                        INK,
                        INK,
                        Some((1.5, GOLD)),
                        None,
                    );
                    k::text(
                        &mut out,
                        x + w / 2.,
                        y,
                        FontRole::SemiBold,
                        px,
                        GOLD,
                        Align::Center,
                        w,
                        0.,
                        t,
                    );
                }
            }
            x += w + FontMeasure.width(FontRole::SemiBold, px, " ");
        }
    }
    out
}

// Narrow perimeter accents only. Existing pages retain their model,
// selection, picture, all counters, buttons and original hit rectangles.
pub fn edges(out: &mut Vec<Prim>, r: Rect, active: bool) {
    let c = if active { GOLD } else { ICE };
    for x in [r.x + 2., r.x + r.w - 5.] {
        let y = r.y + r.h / 2.;
        for (dy, h) in [(-23., 5.), (-13., 26.), (18., 5.)] {
            bar(out, Rect::new(x, y + dy, 3., h), c);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_empty_or_clipped_card() {
        assert!(Card::fit(Style::Guide, vec![]).is_none());
        assert!(
            Card::fit(
                Style::Guide,
                vec![vec![Piece::Text("W".repeat(400), false)].into()]
            )
            .is_none()
        );
    }
}
