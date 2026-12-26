//! Native gameplay geometry. The pack supplies a single presentation's values.
//! Position and extent are fractions of the active game picture.
use super::{
    kit::Scale,
    prim::{Align, Border, FontRole, Prim, Rect, Rgba, TextRun},
    slant_style::{CYAN, PLATE},
    stage3::Style,
};

#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub rect: [f32; 4],
    pub ink: Rgba,
    pub image: Option<u32>,
    pub angle: f32,
}
/// A contact on the radar: a share of the game's picture, like `Radar::centre`.
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub at: [f32; 2],
    pub sign: Sign,
    pub alpha: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Enemy,
    Friend,
    Goal,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailKind {
    Boss,
    /// One of the two bars of a duel.
    Duel,
    Small,
}
#[derive(Clone, Copy)]
pub struct Radar {
    pub centre: [f32; 2],
    pub radius: [f32; 2],
    pub ring: [f32; 2],
    pub opacity: [f32; 3],
}
#[derive(Clone, Copy)]
pub struct Rail {
    pub centre: [f32; 2],
    pub reverse: bool,
    pub fraction: f32,
    pub opacity: [f32; 3],
    pub kind: RailKind,
    /// The game's own small picture of whose bar it is.
    pub portrait: Option<Mark>,
}
#[derive(Clone, Copy)]
pub enum Gauge {
    Panel {
        rect: [f32; 4],
        opacity: f32,
    },
    Segment {
        rect: [f32; 4],
        ink: Rgba,
    },
    Pips {
        origin: [f32; 2],
        /// Steps left (a part of one counts), and their colour. `pips`: which steps there are, lit or not.
        lit: f32,
        ink: Rgba,
        pips: [Option<f32>; 10],
        cap: f32,
    },
    Charge {
        end: [f32; 2],
        size: [f32; 2],
        ink: Rgba,
    },
}
#[derive(Default)]
pub struct Instruments {
    pub radar: Option<Radar>,
    pub contacts: Vec<Contact>,
    pub heading: Option<Mark>,
    pub rails: Vec<Rail>,
    pub gauges: Vec<Gauge>,
    pub symbols: Vec<Mark>,
    pub tally: Option<(String, Option<Mark>)>,
}
fn colour(rgb: [f32; 3], a: f32) -> Rgba {
    let [r, g, b] = rgb.map(|c| (255. * c).round() as u8);
    Rgba::rgba(r, g, b, a)
}
fn coords(view: Rect, [x, y, w, h]: [f32; 4]) -> Rect {
    Rect::new(
        view.x + x * view.w,
        view.y + y * view.h,
        w * view.w,
        h * view.h,
    )
}
fn box_fill(out: &mut Vec<Prim>, rect: Rect, fill: Rgba, radius: f32) {
    if rect.w > 0. && rect.h > 0. && fill.a != 0 {
        out.push(Prim::RRect {
            rect,
            radius: radius.min(rect.h * 0.5).min(rect.w * 0.5),
            fill,
            border: None,
        });
    }
}
fn panel(out: &mut Vec<Prim>, rect: Rect, cut: f32, a: f32, b: f32) {
    let s = Style::default();
    out.push(Prim::Chamfer {
        rect,
        cut,
        top: colour(s.panel, a),
        bottom: colour(s.background, a),
        border: Some(Border {
            width: 1.55,
            colour: colour(s.rim, b),
        }),
        glow: None,
    });
}
fn draw_mark(out: &mut Vec<Prim>, view: Rect, m: &Mark) {
    let rect = coords(view, m.rect);
    if let Some(id) = m.image {
        out.push(Prim::Image {
            rect,
            id,
            radius: 0.,
            tint: m.ink,
        });
    } else {
        box_fill(out, rect, m.ink, rect.h * 0.5);
    }
}
pub fn wheel(out: &mut Vec<Prim>, value: f32, opacity: f32) {
    // In the Orbit wheel, immediately below the selected item's detail.
    let s = Style::default();
    let mut track = Rect::new(584., 460., 112., 4.);
    box_fill(out, track, colour(s.background, opacity), 2.);
    track.w *= value;
    box_fill(out, track, colour(s.spark, opacity), 2.);
}
fn gauge(out: &mut Vec<Prim>, view: Rect, g: Gauge) {
    let s = Style::default();
    match g {
        Gauge::Panel { rect, opacity } => {
            let r = coords(view, rect);
            box_fill(out, r, PLATE.tint(0.86 * opacity), 0.);
            box_fill(out, Rect::new(r.x, r.bottom() - 2., r.w, 2.), CYAN.tint(opacity), 0.);
        }
        Gauge::Segment { rect, ink } => box_fill(out, coords(view, rect), ink, 1.5),
        Gauge::Charge {
            end: [x, y],
            size: [w, h],
            ink,
        } => {
            box_fill(out, coords(view, [x - w, y - h / 2., w, h]), ink, 2.);
        }
        Gauge::Pips {
            origin: [x, y],
            lit,
            ink,
            pips,
            cap,
        } => {
            let steps = pips.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
            let r = coords(view, [x, y - 0.017, steps as f32 * 0.02, 0.034]);
            panel(out, r, 5., cap * 0.9, cap);
            for (i, pip) in pips.iter().enumerate() {
                if let Some(a) = pip {
                    let step = view.w * 0.02;
                    let p = Rect::new(r.x + i as f32 * step + 1.5, r.y + 4., step - 3., r.h - 8.);
                    let part = (lit - i as f32).clamp(0., 1.);
                    if part > 0.05 {
                        box_fill(out, Rect::new(p.x, p.y, p.w * part, p.h), Rgba { a: (255. * a) as u8, ..ink }, 2.);
                    }
                }
            }
        }
    }
}
impl Instruments {
    /// What the slanted HUD lays out itself (`hud_slant.rs`).
    pub fn live(&self, corners: bool, scale: f32, word: String) -> super::hud::Live {
        super::hud::Live {
            corners,
            scale,
            word,
            radar: self.radar,
            contacts: self.contacts.clone(),
            heading: self.heading,
            rails: self.rails.clone(),
            tally: self.tally.clone(),
        }
    }
    pub fn paint(&self, out: &mut Vec<Prim>, width: u32, height: u32) {
        let s = Scale::fit(width, height);
        let view = Rect::new(-s.ox / s.s, -s.oy / s.s, s.win_w / s.s, s.win_h / s.s);
        for g in &self.gauges {
            gauge(out, view, *g)
        }
        for m in &self.symbols {
            draw_mark(out, view, m)
        }
    }
}

/// Draw from the selected terrain's own UV space, clipped by the native kit.
/// Mark coordinates are normalized to the live source viewport, including pan.
pub fn area(
    out: &mut Vec<Prim>,
    slot: Rect,
    src: [f32; 4],
    terrain: Mark,
    marks: &[Mark],
    labels: &[([f32; 4], String)],
) {
    let [x, y, w, h] = src;
    if w <= 0. || h <= 0. {
        return;
    }
    let view = Rect::new(
        slot.x - x * slot.w / w,
        slot.y - y * slot.h / h,
        slot.w / w,
        slot.h / h,
    );
    out.push(Prim::ClipPush {
        rect: slot,
        radius: 0.,
    });
    draw_mark(out, view, &terrain);
    for m in marks {
        draw_mark(out, view, m)
    }
    for (rect, name) in labels {
        let r = coords(view, *rect);
        box_fill(out, r, Rgba::rgb(0x061625).tint(0.82), 4.);
        out.push(Prim::Text(TextRun {
            x: r.x + r.w / 2.,
            y: r.y + r.h / 2.,
            px: (r.h * 0.68).clamp(12., 22.),
            max_w: r.w.max(1.),
            track: 0.,
            text: name.clone(),
            align: Align::Center,
            colour: Rgba::rgb(0xf5fbff),
            role: FontRole::SemiBold,
        }));
    }
    out.push(Prim::ClipPop);
}

/// `v.floor() as i32` without the call into the C library (two of them a pixel of `turn`).
#[inline(always)]
fn floor(v: f32) -> i32 {
    let t = v as i32;
    t - (t as f32 > v) as i32
}

/// Rotate the authored marker about its centre. Pad to the diagonal so the
/// corners survive at oblique headings. The caller expands its box equally.
pub fn turn(src: &[u8], w: u32, h: u32, angle: f32) -> (u32, u32, Vec<u8>) {
    let side = (w as f32).hypot(h as f32).ceil() as u32;
    let mut dst = vec![0; side as usize * side as usize * 4];
    let (sin, cos) = angle.sin_cos();
    for y in 0..side {
        for x in 0..side {
            let u = x as f32 + 0.5 - side as f32 / 2.;
            let v = y as f32 + 0.5 - side as f32 / 2.;
            let a = floor(cos * u + sin * v + w as f32 / 2.);
            let b = floor(-sin * u + cos * v + h as f32 / 2.);
            if a < 0 || b < 0 || a >= w as i32 || b >= h as i32 {
                continue;
            }
            let i = (4 * (a as u32 + w * b as u32)) as usize;
            let j = (4 * (x + y * side)) as usize;
            dst[j..j + 4].copy_from_slice(&src[i..i + 4]);
        }
    }
    (side, side, dst)
}
