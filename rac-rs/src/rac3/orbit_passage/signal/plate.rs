//! Overlay coordinates in the same 1280 × 720 safe area as Orbit.
use super::{Card, market::Detail};
use rac_engine::ui::{
    font::FontMeasure,
    kit::{
        skin2 as k,
        text::{TextMeasure, wrap},
    },
    orbit::{
        paint::{self as ink, GOLD, ICE, INK, PALE, WHITE},
        passage::Piece,
    },
    prim::{Align, FontRole, Prim, Rect, Rgba},
};

fn bar(p: &mut Vec<Prim>, x: f32, y: f32, w: f32, h: f32, c: Rgba) {
    p.push(Prim::RRect {
        rect: Rect::new(x, y, w, h),
        radius: 0.5 * w.min(h),
        fill: c,
        border: None,
    })
}
fn line(p: &mut Vec<Prim>, x: f32, y: f32, w: f32, px: f32, c: Rgba, s: &str) {
    k::text(p, x, y, FontRole::SemiBold, px, c, Align::Center, w, 0., s);
}
fn rules(p: &mut Vec<Prim>, cy: f32, a: f32) {
    for sign in [-1., 1.] {
        let x = 640. + sign * 99.;
        bar(p, x - 70., cy - 1., 140., 2., ICE.tint(0.52 * a));
        bar(p, 640. + sign * 15. - 2., cy - 2., 4., 4., ICE.tint(a));
    }
    bar(p, 636., cy - 4., 8., 8., GOLD.tint(a));
}
fn legal(p: &mut Vec<Prim>, s: &str, a: f32) {
    let mut px = 19.;
    let rows = loop {
        let lines = wrap(&FontMeasure, FontRole::SemiBold, px, s, 1000.);
        if lines.len() <= 5 || px <= 13. {
            break lines;
        }
        px -= 1.;
    };
    let top = 652. - (rows.len().saturating_sub(1)) as f32 * (px + 7.);
    bar(p, 168., top - 30., 944., 1., ICE.tint(0.32 * a));
    for (i, t) in rows.iter().enumerate() {
        line(
            p,
            640.,
            top + i as f32 * (px + 7.),
            1010.,
            px,
            PALE.tint(a),
            t,
        );
    }
}
fn width(part: &Piece, px: f32) -> f32 {
    match part {
        Piece::Text(t, _) => FontMeasure.width(FontRole::SemiBold, px, t),
        Piece::Key(t) => FontMeasure.width(FontRole::SemiBold, px, t) + 14.,
        Piece::Pad(_) => px + 8.,
    }
}
fn parts(p: &mut Vec<Prim>, items: &[Piece], cy: f32, max: f32, base: f32) {
    let span = |px| {
        items.iter().map(|t| width(t, px)).sum::<f32>()
            + items.len().saturating_sub(1) as f32 * px * 0.25
    };
    let mut px = base;
    while px > 11. && span(px) > max {
        px -= 0.5
    }
    let scale = (max / span(px).max(1.)).min(1.);
    let mut x = 640. - span(px) * scale * 0.5;
    for item in items {
        let w = width(item, px) * scale;
        match item {
            Piece::Text(t, hot) => line(
                p,
                x + w * 0.5,
                cy,
                w + 1.,
                px * scale,
                if *hot { ICE } else { WHITE },
                t,
            ),
            Piece::Pad(s) => p.push(Prim::Glyph {
                rect: Rect::new(x, cy - w / 2., w, w),
                kind: crate::host_screens::look().glyphs.glyph(*s),
                colour: GOLD,
            }),
            Piece::Key(t) => {
                bar(p, x, cy - px * 0.6, w, px * 1.2, GOLD);
                line(p, x + w * 0.5, cy, w, px * scale, INK, t);
            }
        }
        x += w + px * scale * 0.25;
    }
}

pub(super) fn shop(p: &mut Vec<Prim>, d: &Detail) {
    if !d.identity.is_empty() {
        bar(p, 477., 39., 326., 34., ICE.tint(0.11));
        line(p, 640., 56., 304., 21., ICE, &d.identity);
    }
    if d.lines.is_empty() {
        return;
    }
    let h = 24. + d.lines.len() as f32 * 30.;
    let y = 628. - h;
    ink::glass(p, Rect::new(369., y, 542., h));
    bar(p, 388., y + 15., 3., h - 30., GOLD);
    for (i, row) in d.lines.iter().enumerate() {
        parts(
            p,
            row,
            y + 27. + 30. * i as f32,
            475.,
            if i == 0 { 21. } else { 18. },
        );
    }
}

// [C] Only the screen perimeter. The GS owns the rotating cockpit mesh,
// its actual screen projection, portrait, lighting and any subtitles.
fn monitor(p: &mut Vec<Prim>) {
    for x in [18., 1259.] {
        for y in [37., 643.] {
            bar(p, x, y, 3., 40., ICE.tint(0.68));
            bar(
                p,
                if x < 640. { x } else { x - 34. },
                if y < 360. { y } else { y + 38. },
                37.,
                2.,
                ICE.tint(0.68),
            );
        }
        for i in 0..3 {
            bar(
                p,
                x,
                349. + i as f32 * 10.,
                3.,
                5.,
                if i == 1 { GOLD } else { ICE.tint(0.55) },
            );
        }
    }
}

pub(in crate::orbit_passage) fn paint(card: &Card) -> Vec<Prim> {
    let mut p = Vec::new();
    match card {
        Card::Imprint {
            legal: copy,
            publisher,
            light,
        } => {
            if !publisher.is_empty() {
                let rows: Vec<_> = publisher.lines().collect();
                for (i, t) in rows.iter().enumerate() {
                    let y = 306. + i as f32 * 52.;
                    ink::label(
                        &mut p,
                        640.,
                        y,
                        1060.,
                        if i == 0 { 46. } else { 28. },
                        if i == 0 {
                            WHITE.tint(*light)
                        } else {
                            ICE.tint(*light)
                        },
                        Align::Center,
                        t,
                    )
                }
                rules(&mut p, 306. + rows.len() as f32 * 52., *light);
            }
            if !copy.is_empty() {
                legal(&mut p, copy, *light)
            }
        }
        Card::Studio(copy, a) => {
            ink::label(
                &mut p,
                640.,
                212.,
                1080.,
                37.,
                WHITE.tint(*a),
                Align::Center,
                copy,
            );
            rules(&mut p, 256., *a);
        }
        Card::Start(copy, rgb, high) => {
            let light = ((*rgb >> 8) & 255) as f32 / 255.;
            let y = if *high { 72. } else { 135. };
            ink::glass(&mut p, Rect::new(739., y - 28., 481., 56.));
            bar(&mut p, 756., y - 13., 4., 26., GOLD);
            line(
                &mut p,
                984.,
                y,
                419.,
                23.,
                WHITE.tint(0.6 + 0.4 * light),
                copy,
            );
        }
        Card::Offer(items) => {
            ink::glass(&mut p, Rect::new(188., 538., 904., 86.));
            bar(&mut p, 209., 560., 4., 42., GOLD);
            bar(&mut p, 1067., 560., 4., 42., ICE);
            parts(&mut p, items, 581., 810., 27.);
        }
        Card::Monitor => monitor(&mut p),
    }
    p
}
