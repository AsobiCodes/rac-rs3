//! Supplemental Orbit elements. All geometry and opacity belong to the submitted picture.
use super::{
    kit::Scale,
    prim::{Border, Prim, Rect, Rgba},
    stage3::Style,
};

#[derive(Clone, Copy)]
pub enum Accent {
    // Layer opacity is independent even where the two shapes coincide.
    Socket {
        at: [f32; 2],
        radius: f32,
        edge: bool,
        alpha: f32,
    },
    Strip {
        rect: [f32; 4],
        alpha: f32,
        edge: bool,
    },
    TimingWindow {
        rect: [f32; 4],
        alpha: f32,
    },
    Hold {
        rect: [f32; 4],
        alpha: f32,
        edge: bool,
    },
    Spinner {
        at: [f32; 2],
        radius: f32,
        angle: f32,
    },
    Portrait {
        rect: [f32; 4],
        id: u32,
        tint: Rgba,
    },
}

pub fn paint(out: &mut Vec<Prim>, width: u32, height: u32, items: &[Accent]) {
    let v = Scale::fit(width, height);
    let s = Style::default();
    let ink = |rgb: [f32; 3], a: f32| {
        let [r, g, b] = rgb.map(|c| (c * 255.) as u8);
        Rgba::rgba(r, g, b, a)
    };
    let bounds = |[x, y, w, h]: [f32; 4]| {
        Rect::new(
            (x * v.win_w - v.ox) / v.s,
            (y * v.win_h - v.oy) / v.s,
            w * v.win_w / v.s,
            h * v.win_h / v.s,
        )
    };
    for &item in items {
        match item {
            Accent::Socket {
                at: [x, y],
                radius,
                edge,
                alpha,
            } => {
                let r = radius * v.win_h / v.s;
                let p = bounds([x, y, 0., 0.]);
                out.push(Prim::RRect {
                    rect: Rect::new(p.x - r, p.y - r, 2. * r, 2. * r),
                    radius: r,
                    fill: ink(s.background, if edge { 0. } else { alpha }),
                    border: edge.then_some(Border {
                        width: (r * 0.075).max(1.),
                        colour: ink(s.spark, alpha),
                    }),
                });
            }
            Accent::Strip { rect, alpha, edge } => {
                let rect = bounds(rect);
                let a = if edge { 0. } else { alpha };
                out.push(Prim::Chamfer {
                    rect,
                    cut: (0.25 * rect.h).min(9.),
                    top: ink(s.panel, a),
                    bottom: ink(s.background, a),
                    border: edge.then_some(Border {
                        width: 1.6,
                        colour: ink(s.rim, alpha),
                    }),
                    glow: None,
                });
            }
            Accent::TimingWindow { rect, alpha } => {
                let r = bounds(rect);
                let ink = Rgba::rgb(0xffcd61);
                out.push(Prim::Chamfer {
                    rect: r,
                    cut: (0.1 * r.w).min(10.),
                    top: ink.tint(0.10 * alpha),
                    bottom: ink.tint(0.17 * alpha),
                    border: Some(Border { width: 3., colour: ink.tint(alpha) }),
                    glow: Some(super::prim::Glow { radius: 8., colour: ink.tint(0.36 * alpha) }),
                });
                out.push(Prim::RRect {
                    rect: Rect::new(r.x + 7., r.cy() - 1.5, (r.w - 14.).max(1.), 3.),
                    radius: 1.5,
                    fill: ink.tint(alpha),
                    border: None,
                });
            }
            Accent::Hold { rect, alpha, edge } => {
                let r = bounds(rect);
                out.push(Prim::RRect {
                    rect: r,
                    radius: (r.h * 0.5).min(r.w * 0.5),
                    fill: ink(s.spark, if edge { 0. } else { alpha * 0.82 }),
                    border: edge.then_some(Border { width: 1.8, colour: ink(s.spark, alpha) }),
                });
            }
            Accent::Spinner {
                at: [x, y],
                radius,
                angle,
            } => {
                let p = bounds([x, y, 0., 0.]);
                let r = radius * v.win_h / v.s;
                for i in 0..16 {
                    let t = i as f32 / 16.;
                    let (dy, dx) = (angle + std::f32::consts::TAU * t).sin_cos();
                    let d = r * (0.16 + 0.12 * t);
                    out.push(Prim::RRect {
                        rect: Rect::new(p.x + r * dx - d / 2., p.y + r * dy - d / 2., d, d),
                        radius: d / 2.,
                        fill: ink(s.spark, 0.22 + 0.78 * t),
                        border: None,
                    });
                }
            }
            Accent::Portrait { rect, id, tint } => {
                let rect = bounds(rect);
                let r = (rect.h * 0.12).min(12.);
                out.push(Prim::RRect {
                    rect: Rect::new(rect.x - 2., rect.y - 2., rect.w + 4., rect.h + 4.),
                    radius: r + 2.,
                    fill: ink(s.panel, tint.a as f32 / 255.),
                    border: Some(Border {
                        width: 1.5,
                        colour: ink(s.rim, tint.a as f32 / 255.),
                    }),
                });
                out.push(Prim::Image {
                    rect,
                    id,
                    radius: r,
                    tint,
                });
            }
        }
    }
}

use super::prim::{Align, FontRole, GlyphKind, TextRun};

pub enum Cue {
    Button(GlyphKind),
    Arrow(usize),
    Key(String),
}
pub fn prompts(out: &mut Vec<Prim>, width: u32, height: u32, rows: &[([f32; 4], f32, Cue)]) {
    let v = Scale::fit(width, height);
    for ([x, y, w, h], alpha, cue) in rows {
        let (cx, cy) = v.to_design(*x * v.win_w, *y * v.win_h);
        let side = (*w * v.win_w).min(*h * v.win_h) / v.s;
        let rect = Rect::new(cx - side / 2., cy - side / 2., side, side);
        let colour = Rgba::rgb(0xfff6df).tint(*alpha);
        match cue {
            Cue::Button(kind) => out.push(Prim::Glyph {
                rect,
                kind: *kind,
                colour,
            }),
            Cue::Key(k) => {
                let span = (k.chars().count() as f32 * 0.49 + 0.38).clamp(1., 2.8) * side;
                out.push(Prim::RRect {
                    rect: Rect::new(cx - span / 2., rect.y, span, side),
                    radius: 3.,
                    fill: Rgba::rgb(0x091b29).tint(*alpha),
                    border: Some(Border {
                        width: 1.3,
                        colour: Rgba::rgb(0xffda82).tint(*alpha),
                    }),
                });
                out.push(Prim::Text(TextRun {
                    x: cx,
                    y: cy,
                    px: side * 0.71,
                    max_w: span - 3.,
                    track: 0.,
                    role: FontRole::SemiBold,
                    align: Align::Center,
                    text: k.clone(),
                    colour,
                }));
            }
            Cue::Arrow(dir) => {
                // Gauge marks in local design space. The head and shaft rotate as one.
                let (dx, dy) = [(0., -1.), (-1., 0.), (0., 1.), (1., 0.)][*dir % 4];
                let unit = side / 12.;
                for i in 0..10 {
                    let along = (4.5 - i as f32) * unit;
                    let cross = if i < 5 {
                        (1. + 2. * i as f32) * unit
                    } else {
                        3. * unit
                    };
                    let (a, b) = if dx == 0. {
                        (cross, unit + 0.2)
                    } else {
                        (unit + 0.2, cross)
                    };
                    out.push(Prim::RRect {
                        rect: Rect::new(cx + dx * along - a / 2., cy + dy * along - b / 2., a, b),
                        radius: 0.,
                        fill: colour,
                        border: None,
                    });
                }
            }
        }
    }
}
