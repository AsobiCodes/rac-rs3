//! Small, non-modal surfaces in 1280x720 design space. The caller supplies
//! the phase, current tick, localized copy and the picture to draw over.
use super::paint::{self, GOLD, ICE, INK, PALE, WHITE};
use crate::ui::popup::{self, At, Popup};
use crate::ui::retail_text::Span;
use crate::ui::{
    font::FontMeasure,
    kit::{skin2 as k, text::TextMeasure},
    prim::{Align, FontRole, GlyphKind, Prim, Rect, Rgba, Symbol},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Load(u8),
    Transit(u8),
    Return,
}

fn block(out: &mut Vec<Prim>, r: Rect, c: Rgba) {
    out.push(Prim::RRect {
        rect: r,
        radius: r.h.min(r.w) * 0.5,
        fill: c,
        border: None,
    });
}

fn dial(out: &mut Vec<Prim>, x: f32, y: f32, tick: u64, tint: Rgba) {
    for n in 0..16 {
        let a = (n as f32 - 4.) * std::f32::consts::TAU / 16.;
        let fade = ((n + 16 - ((tick / 3) % 16) as i32) % 16) as f32;
        let size = if fade == 0. { 6. } else { 3.5 };
        let c = if fade == 0. {
            GOLD
        } else {
            tint.tint(0.20 + fade * 0.05)
        };
        block(
            out,
            Rect::new(
                x + a.cos() * 21. - size / 2.,
                y + a.sin() * 21. - size / 2.,
                size,
                size,
            ),
            c,
        );
    }
}

fn corners(out: &mut Vec<Prim>, pad: f32, tint: Rgba) {
    for x in [pad, 1280. - pad] {
        for y in [pad, 720. - pad] {
            let l = if x < 640. { x } else { x - 46. };
            let t = if y < 360. { y } else { y - 21. };
            k::glow_bar(out, Rect::new(l, y - 1., 46., 2.), tint, 4.);
            block(out, Rect::new(x - 1., t, 2., 21.), tint);
        }
    }
}

/// Phase marks are discrete. The revolving marker is activity, never an ETA.
pub fn transition(phase: Phase, tick: u64, label: &str) -> Vec<Prim> {
    let mut out = Vec::new();
    let transit = matches!(phase, Phase::Transit(_));
    let stage = match phase {
        Phase::Load(n) | Phase::Transit(n) => n.min(5),
        Phase::Return => {
            // Keep the original fade completely clear at the centre.
            corners(&mut out, 32., GOLD.tint(0.66));
            dial(&mut out, 1196., 634., tick, PALE);
            return out;
        }
    };
    corners(&mut out, 28. + stage as f32 * 1.4, ICE.tint(0.62));
    let x = if transit { 471. } else { 875. };
    let y = 584.;
    paint::glass(&mut out, Rect::new(x, y, 338., 84.));
    dial(&mut out, x + 45., y + 42., tick, ICE);
    if transit {
        out.push(Prim::Chevron {
            rect: Rect::new(x + 37., y + 34., 16., 16.),
            right: true,
            colour: GOLD,
        });
    } else {
        block(&mut out, Rect::new(x + 41., y + 38., 8., 8.), GOLD);
    }
    paint::label(
        &mut out,
        x + 88.,
        y + 30.,
        228.,
        28.,
        WHITE,
        Align::Left,
        label,
    );
    for n in 0..5 {
        let c = if n < stage {
            ICE
        } else if n == stage {
            GOLD
        } else {
            PALE.tint(0.26)
        };
        block(
            &mut out,
            Rect::new(x + 88. + 46. * n as f32, y + 57., 40., 4.),
            c,
        );
    }
    out
}

/// Extra artwork for an existing dialog. Preserve the kit's entire body,
/// button geometry, device names, interaction and hit targets.
pub fn badge(out: &mut Vec<Prim>, bounds: Rect, _tick: u64) {
    // A one-line dialog has room for a larger title. Never change the
    // button text, geometry or a wrapped translation.
    if bounds.h <= 180. {
        for p in out.iter_mut() {
            if let Prim::Text(run) = p {
                if (run.y - (bounds.y + 56.)).abs() <= 2. && run.max_w >= 400. {
                    run.px = 30.;
                    run.role = FontRole::SemiBold;
                    run.colour = WHITE;
                }
            }
        }
    }
    let x = bounds.x + bounds.w * 0.5;
    let y = (bounds.y - 36.).max(32.);
    paint::glass(out, Rect::new(x - 46., y - 29., 92., 58.));
    for i in 0..2 {
        out.push(Prim::Chevron {
            rect: Rect::new(x - 20. + i as f32 * 18., y - 10., 20., 20.),
            right: true,
            colour: if i == 0 { ICE } else { GOLD },
        });
    }
}

/// An award above the hint's place.
pub fn award(copy: &str, w: u32, h: u32) -> Vec<Prim> {
    let mut out = Vec::new();
    popup::paint(&mut out, &Popup { rows: vec![vec![Span::Text(copy.into())]], alpha: 1., ..Popup::default() }, w, h, At::Above(566.));
    out
}

/// The save notice owns its icon, localized body and eventual confirm key.
/// A card silhouette with a recessed label, chips and a lit status LED.
fn card_icon(out: &mut Vec<Prim>, r: Rect) {
    // Drawn on a field of 116 x 116.
    let k = r.h / 116.;
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::new(r.x + (7. + x) * k, r.y + y * k, w * k, h * k);
    let shape = |out: &mut Vec<Prim>, x, y, w, h, cut: f32, fill| {
        k::chamfer(out, at(x, y, w, h), cut * k, fill, fill, None, None);
    };
    shape(out, 0., 0., 102., 116., 12., ICE);
    shape(out, 3., 3., 96., 110., 10., INK);
    shape(out, 14., 16., 74., 40., 4., PALE);
    shape(out, 22., 27., 58., 5., 1., INK);
    shape(out, 22., 38., 40., 5., 1., INK);
    block(out, at(74., 65., 10., 10.), ICE);
    for n in 0..6 {
        shape(out, 17. + 12. * n as f32, 85., 8., 19., 1., GOLD);
    }
}

pub fn saving(body: &str, hint: Option<(Option<&str>, &str)>, confirm: GlyphKind, w: u32, h: u32) -> Vec<Prim> {
    let mut out = Vec::new();
    let mut rows = vec![vec![Span::Text(body.into())]];
    if let Some((key, label)) = hint {
        rows.push(vec![key.map_or(Span::Pad(confirm), |k| Span::Key(k.into())), Span::Text(format!(" {}", label.trim()))]);
    }
    if let Some((_, sign)) = popup::paint(&mut out, &Popup { rows, sign: true, alpha: 1., ..Popup::default() }, w, h, At::Foot) {
        card_icon(&mut out, sign);
    }
    out
}

#[derive(Clone, Debug)]
pub enum Piece {
    Text(String, bool),
    Key(String),
    Pad(Symbol),
}

/// A tip at the foot. While its plate opens or closes (`edge`) nothing stands there yet.
pub fn help(parts: &[Piece], glyphs: crate::ui::GlyphSet, edge: Option<(f32, f32)>, w: u32, h: u32) -> Vec<Prim> {
    let mut out = Vec::new();
    if edge.is_some() { return out }
    let mut row = Vec::new();
    for p in parts {
        let stop = matches!(p, Piece::Text(t, _) if t.starts_with(['.', ',', '!', '?', ')']));
        if !row.is_empty() && !stop { row.push(Span::Text(" ".into())); }
        row.push(match p {
            Piece::Text(t, _) => Span::Text(t.clone()),
            Piece::Key(k) => Span::Key(k.clone()),
            Piece::Pad(s) => Span::Pad(glyphs.glyph(*s)),
        });
    }
    popup::paint(&mut out, &Popup { rows: vec![row], alpha: 1., ..Popup::default() }, w, h, At::Foot);
    out
}
