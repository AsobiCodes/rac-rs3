//! Action bindings on a five-line game panel. The text may switch from
//! controller symbols to remapped keys while the panel remains open.
use super::*;
use crate::ui::retail_text::Span;

pub(super) fn actions(out: &mut Vec<Prim>, p: &Panel, left: f32, bottom: f32, k: f32) {
    let paint = Paint { style: Style::default(), x: left, y: bottom - 148. * k, k };
    paint.draw(out, &[
        Plate(0, 0, 350, 148),
        Line(19, 0, 89, 2, Gold),
        Label(18, 23, 152, 22, 2, Gold),
        Label(187, 23, 146, 22, 3, Rim),
        Line(18, 43, 314, 1, Muted),
    ], p);
    let cell = |b: &Option<Span>| match b {
        Some(Span::Key(key)) => (key.chars().count() as i16 * 10 + 16).clamp(34, 138),
        Some(Span::Pad(_)) => 24,
        _ => 0,
    };
    let width = p.actions.iter().map(cell).max().unwrap_or(0);
    let inset = if width > 0 { width + 12 } else { 0 };
    for (row, line) in [0, 1, 4].into_iter().enumerate() {
        let cy = 64 + row as i16 * 30;
        let item = &p.actions[row];
        let alpha = p.line_alpha[line];
        let ink = paint.ink(Rim, p).tint(alpha);
        let x = 18 + (width - cell(item)) / 2;
        match item {
            Some(Span::Pad(kind)) => out.push(Prim::Glyph {
                rect: paint.rect(x, cy - 12, 24, 24),
                kind: *kind,
                colour: ink,
            }),
            Some(Span::Key(key)) => {
                let r = paint.rect(x, cy - 12, cell(item), 24);
                out.push(Prim::RRect {
                    rect: r,
                    radius: 5. * k,
                    fill: paint.ink(Dark, p).tint(alpha),
                    border: Some(Border { width: k, colour: ink }),
                });
                out.push(Prim::Text(TextRun {
                    x: r.x + 0.5 * r.w, y: r.y + 0.5 * r.h, px: 17. * k, max_w: r.w - 8. * k,
                    track: 0., text: key.clone(), align: Align::Center, colour: ink, role: FontRole::SemiBold,
                }));
            }
            _ => {}
        }
        let colour = if row == 2 { Gold } else { White };
        paint.draw(out, &[Label(18 + inset, cy, 314 - inset, 21, line, colour)], p);
    }
}
