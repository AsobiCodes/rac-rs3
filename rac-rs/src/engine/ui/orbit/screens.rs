//! Picture-local Orbit surfaces. Text, bindings and focus come from the pack.
use super::paint::{GOLD, ICE, INK, PALE, WHITE, focus, glass};
use crate::ui::{
    font::FontMeasure,
    kit::TextMeasure,
    prim::{Align, FontRole, Prim, Rect, Rgba, TextRun},
    retail_text::Span,
};

pub type Row = Vec<Span>;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Face {
    #[default]
    Dialog,
    Notice,
    Terminal,
    Shop,
    Start(bool),
    Demo(f32),
    Slots {
        cells: Vec<String>,
        cursor: usize,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub face: Face,
    pub heading: String,
    pub rows: Vec<Row>,
    // The mask is the game's action, independent of the displayed device.
    pub actions: Vec<(u16, Row)>,
}

fn width(span: &Span, px: f32) -> f32 {
    match span {
        Span::Text(t) => FontMeasure.width(FontRole::SemiBold, px, t),
        Span::Key(k) => (FontMeasure.width(FontRole::SemiBold, px * 0.78, k) + px * 0.88).max(px * 1.55),
        Span::Pad(_) => px * 1.58,
    }
}

fn total(row: &[Span], px: f32) -> f32 {
    row.iter().map(|s| width(s, px)).sum()
}

fn words(rows: &[Row], px: f32, limit: f32) -> Vec<Row> {
    let mut result = Vec::new();
    for row in rows {
        let mut line = Vec::new();
        let mut used = 0.;
        let mut add = |part: Span| {
            let w = width(&part, px);
            if used > 0. && used + w > limit {
                result.push(std::mem::take(&mut line));
                used = 0.;
            }
            used += w;
            if let Span::Text(s) = &part {
                if let Some(Span::Text(t)) = line.last_mut() {
                    t.push_str(s);
                    return;
                }
            }
            line.push(part);
        };
        for s in row {
            match s {
                Span::Text(t) => {
                    for word in t.split_inclusive(char::is_whitespace) {
                        add(Span::Text(word.into()));
                    }
                }
                _ => add(s.clone()),
            }
        }
        result.push(line);
    }
    result
}

fn bar(out: &mut Vec<Prim>, r: Rect, colour: Rgba) {
    out.push(Prim::RRect {
        rect: r,
        radius: (r.h * 0.25).min(6.),
        fill: colour,
        border: None,
    });
}

fn label(out: &mut Vec<Prim>, s: &str, x: f32, y: f32, px: f32, w: f32, colour: Rgba) {
    out.push(Prim::Text(TextRun {
        text: s.to_owned(),
        x,
        y,
        px,
        colour,
        max_w: w,
        role: FontRole::SemiBold,
        align: Align::Center,
        track: 0.,
    }));
}

fn line(out: &mut Vec<Prim>, row: &[Span], r: Rect, size: f32, dark: bool, alpha: f32) {
    let px = size * (r.w / total(row, size).max(1.)).min(1.);
    let mut x = r.cx() - total(row, px) * 0.5;
    let y = r.cy();
    let ink = if dark { INK } else { WHITE };
    for part in row {
        let w = width(part, px);
        let cx = x + w * 0.5;
        match part {
            Span::Text(t) => label(out, t, cx, y, px, w + 1., ink.tint(alpha)),
            Span::Key(k) => {
                bar(
                    out,
                    Rect::new(x + 2., y - 0.59 * px, (w - 4.).max(1.), px * 1.18),
                    if dark { INK } else { ICE }.tint(alpha),
                );
                label(
                    out,
                    k,
                    cx,
                    y,
                    px * 0.78,
                    (w - 6.).max(1.),
                    if dark { WHITE } else { INK }.tint(alpha),
                );
            }
            Span::Pad(kind) => {
                let d = px * 1.26;
                out.push(Prim::Glyph {
                    rect: Rect::new(cx - d * 0.5, y - d * 0.5, d, d),
                    kind: *kind,
                    colour: if dark { INK } else { GOLD }.tint(alpha),
                });
            }
        }
        x += w;
    }
}

fn slots(out: &mut Vec<Prim>, cells: &[String], cursor: usize, y: f32) {
    let pitch = (700. / cells.len().max(1) as f32).min(82.);
    let left = 640. - pitch * cells.len() as f32 * 0.5;
    for (i, s) in cells.iter().enumerate() {
        let r = Rect::new(left + pitch * i as f32 + 4., y, pitch - 8., 65.);
        if i == cursor {
            focus(out, r);
        } else {
            glass(out, r);
        }
        label(
            out,
            s,
            r.cx(),
            r.cy(),
            34.,
            r.w - 8.,
            if i == cursor { INK } else { WHITE },
        );
    }
}

/// Return design-space hit rectangles in precisely the same order as the actions.
pub fn paint(out: &mut Vec<Prim>, s: &Sheet, alpha: f32, bottom: f32) -> (Vec<Rect>, f32) {
    let mut hits = Vec::new();
    if let Face::Start(high) = s.face {
        let r = Rect::new(647., if high { 42. } else { 103. }, 574., 64.);
        glass(out, r);
        bar(out, Rect::new(r.x + 15., r.y + 15., 4., 34.), GOLD);
        if let Some((_, row)) = s.actions.first() {
            line(out, row, r.inset(24.), 25., false, alpha);
            hits.push(r);
        }
        return (hits, r.y);
    }
    let notice = matches!(s.face, Face::Notice | Face::Demo(_));
    let editor = matches!(s.face, Face::Slots { .. });
    let head = if s.heading.is_empty() { 0. } else { 60. };
    let actions = if s.actions.is_empty() { 0. } else { 74. };
    let cells = if editor { 90. } else { 0. };
    let extra = head + cells + actions + 56.;
    let cap = if notice { 944. } else { 850. };
    let mut px = if notice { 24. } else { 26. };
    let mut rows = words(&s.rows, px, cap);
    while px > 16. && rows.len() as f32 * px * 1.36 + extra > 648. {
        px -= 1.;
        rows = words(&s.rows, px, cap);
    }
    let pitch = (px * 1.36).min((648. - extra) / rows.len().max(1) as f32);
    let height = extra + rows.len() as f32 * pitch;
    let widest = rows.iter().map(|r| total(r, px)).fold(0., f32::max);
    let width = if editor {
        868.
    } else if head > 0. {
        932.
    } else {
        (widest + 92.).clamp(
            526_f32.max(s.actions.len() as f32 * 249.).min(cap + 92.),
            cap + 92.,
        )
    };
    let y = if notice {
        (bottom - height).max(22.)
    } else {
        (720. - height) * 0.5
    };
    let r = Rect::new(640. - width * 0.5, y, width, height);
    if matches!(s.face, Face::Notice) {
        crate::ui::slant_style::plate_kit(out, r, alpha);
    } else {
        glass(out, r);
        bar(out, Rect::new(r.cx() - 69., y, 138., 3.), GOLD.tint(alpha));
    }
    let mut top = y + 28.;
    if head > 0. {
        label(out, &s.heading, r.cx(), top + 16., 34., width - 84., WHITE);
        bar(
            out,
            Rect::new(r.x + 44., top + 45., width - 88., 1.5),
            ICE.tint(0.52),
        );
        top += head;
    }
    if let Face::Slots { cells, cursor } = &s.face {
        slots(out, cells, *cursor, top + 6.);
        top += 90.;
    }
    for row in rows {
        line(
            out,
            &row,
            Rect::new(r.x + 38., top, width - 76., pitch),
            px.min(pitch * 0.8),
            false,
            alpha,
        );
        top += pitch;
    }
    if let Face::Demo(fraction) = s.face {
        bar(
            out,
            Rect::new(
                r.x + 30.,
                r.bottom() - 12.,
                (width - 60.) * fraction.clamp(0., 1.),
                2.,
            ),
            PALE,
        );
    }
    let n = s.actions.len() as f32;
    let w = ((width - 64.) / n.max(1.)).min(320.);
    for (i, (_, row)) in s.actions.iter().enumerate() {
        let hit = Rect::new(640. + (i as f32 - 0.5 * n) * w + 6., top + 20., w - 12., 50.);
        // PAL binds answers directly to different buttons. A choice has no cursor.
        let single = n == 1.;
        if single {
            focus(out, hit);
        } else {
            glass(out, hit);
        }
        if row.is_empty() && editor && i < 4 {
            direction(out, hit, i);
        } else {
            line(out, row, hit.inset(12.), 23., single, 1.);
        }
        hits.push(hit);
    }
    (hits, y - 12.)
}

// Barlow has no U+2190..U+2193. Keep the four pad directions in kit geometry.
fn direction(out: &mut Vec<Prim>, r: Rect, index: usize) {
    if index < 2 {
        out.push(Prim::Chevron {
            rect: Rect::new(r.cx() - 8., r.cy() - 12., 16., 24.),
            right: index == 1,
            colour: GOLD,
        });
        return;
    }
    let sign = if index == 2 { 1. } else { -1. };
    for offset in -10i32..=10 {
        let y = r.cy() + sign * (offset.abs() as f32 - 5.);
        bar(out, Rect::new(r.cx() + offset as f32 - 1., y - 2., 2., 4.), GOLD);
    }
}
