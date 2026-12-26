//! C11 PAL interruptions. The game supplies every word and caption.
//! In-place overlays preserve the shop, underlying menu, art and counters.
use super::paint::{self, GOLD, ICE, INK, PALE, WHITE};
use crate::ui::{
    font::FontMeasure,
    kit::{skin2 as k, text::wrap},
    prim::{Align, FontRole, GlyphKind, Prim, Rect, Rgba},
};

#[derive(Clone, PartialEq, Eq)]
pub struct Panel {
    pub title: Option<String>,
    pub body: String,
    pub hint: Option<String>,
    pub prefix: String,
    pub keyboard: Option<String>,
    pub terminal: bool,
    pub memorial: bool,
}

fn dot(out: &mut Vec<Prim>, x: f32, y: f32, d: f32, fill: Rgba) {
    out.push(Prim::RRect {
        rect: Rect::new(x - d / 2., y - d / 2., d, d),
        radius: d / 2.,
        fill,
        border: None,
    });
}

fn halo(out: &mut Vec<Prim>, x: f32, y: f32, field: u64, fixed: bool) {
    for i in 0..16 {
        let a = (i as f32 - 4.) * std::f32::consts::TAU / 16.;
        let head = if fixed { 0 } else { (field / 3 % 16) as i32 };
        let age = (16 + head - i) % 16;
        let tint = if age == 0 {
            GOLD
        } else {
            ICE.tint(1. - age as f32 * 0.052)
        };
        dot(
            out,
            x + 22. * a.cos(),
            y + 22. * a.sin(),
            if age == 0 { 7. } else { 4. },
            tint,
        );
    }
    if fixed {
        k::glow_bar(out, Rect::new(x - 8., y - 1., 16., 2.), GOLD, 4.);
        k::glow_bar(out, Rect::new(x - 1., y - 8., 2., 16.), GOLD, 4.);
    }
}

fn caption(out: &mut Vec<Prim>, confirm: GlyphKind, p: &Panel, x: f32, y: f32, w: f32, text: &str) {
    let width = w.min(if p.prefix.is_empty() { 416. } else { 656. });
    let r = Rect::new(x - width / 2., y - 28., width, 56.);
    k::chamfer(out, r, 9., INK, INK, Some((1., ICE.tint(0.65))), None);
    let mut left = r.x + 19.;
    if !p.prefix.is_empty() {
        let before = width * 0.2;
        paint::label(out, left + before, y, before, 22., PALE, Align::Right, &p.prefix);
        left += before + 12.;
    }
    if let Some(key) = p.keyboard.as_deref() {
        paint::label(out, left + 38., y, 76., 21., GOLD, Align::Center, key);
        left += 88.;
    } else {
        out.push(Prim::Glyph {
            rect: Rect::new(left, y - 16., 32., 32.),
            kind: confirm,
            colour: ICE,
        });
        left += 46.;
    }
    k::text(
        out,
        left,
        y,
        FontRole::SemiBold,
        23.,
        WHITE,
        Align::Left,
        r.x + r.w - 16. - left,
        0.,
        text,
    );
}

pub fn append(out: &mut Vec<Prim>, p: &Panel, field: u64, confirm: GlyphKind) {
    let (cx, width) = if p.terminal { (802., 798.) } else { (640., 910.) };
    let max_w = width - 94.;
    let mut px = if p.memorial { 26. } else { 28. };
    let rows = loop {
        let v: Vec<String> = p
            .body
            .lines()
            .flat_map(|line| wrap(&FontMeasure, FontRole::SemiBold, px, line, max_w))
            .collect();
        if px <= 15. || v.len() as f32 * (px + 9.) <= 326. {
            break v;
        }
        px -= 1.;
    };
    let step = (px + 9.).min(336. / rows.len().max(1) as f32);
    let body_h = step * rows.len() as f32;
    let footer = if p.hint.is_some() { 82. } else { 0. };
    let height = 134. + body_h + footer;
    let r = Rect::new(cx - width / 2., 360. - height / 2., width, height);
    // Solid inner face keeps the old waiting caption from bleeding through.
    k::chamfer(
        out,
        r,
        15.,
        Rgba::rgb(0x113f64),
        Rgba::rgb(0x041128),
        Some((1.4, ICE.tint(0.86))),
        Some((ICE.tint(0.24), 10.)),
    );
    k::glow_bar(out, Rect::new(r.x + 18., r.y, width * 0.34, 2.), ICE, 4.);
    let cy = r.y + 52.;
    if let Some(s) = &p.title {
        paint::label(out, cx, cy, max_w, 36., GOLD, Align::Center, s);
    } else {
        halo(out, cx, cy, field, p.hint.is_some());
    }
    for sign in [-1., 1.] {
        dot(out, cx + sign * (width / 2. - 34.), cy, 5., GOLD);
    }
    for (i, line) in rows.iter().enumerate() {
        let y = r.y + 92. + (i as f32 + 0.5) * step;
        k::text(
            out,
            cx,
            y,
            FontRole::SemiBold,
            px.min(step * 0.86),
            if p.memorial && i == 0 { GOLD } else { WHITE },
            Align::Center,
            max_w,
            0.,
            line,
        );
    }
    if let Some(hint) = &p.hint {
        caption(out, confirm, p, cx, r.y + height - 58., max_w, hint);
    }
}

// The outer rails stay clear of all inner widgets, including the eight
// live letters and the shop's price, icon, model and action captions.
#[derive(Clone, Copy)]
pub enum Edge {
    Demo(u32),
    Editor(u8),
    Ship,
}

pub fn edge(out: &mut Vec<Prim>, kind: Edge) {
    let accent = if matches!(kind, Edge::Ship) { GOLD } else { ICE };
    for x in [14., 1263.] {
        for y in [16., 646.] {
            k::glow_bar(out, Rect::new(x, y, 3., 58.), accent, 5.);
        }
    }
    for y in [14., 703.] {
        for x in [18., 1142.] {
            k::glow_bar(out, Rect::new(x, y, 120., 2.), accent, 4.);
        }
        for x in [151., 1129.] {
            dot(out, x, y + 1., 5., GOLD);
        }
    }
    match kind {
        Edge::Demo(t) => {
            k::glow_bar(out, Rect::new(486., 700., 308., 3.), INK, 3.);
            let w = 308. * (151 - t.min(151)) as f32 / 151.;
            if w > 0. {
                k::glow_bar(out, Rect::new(640. - w / 2., 700., w, 3.), GOLD, 4.);
            }
        }
        Edge::Editor(bits) => {
            for i in 0..8 {
                let col = if bits & (1 << i) != 0 { GOLD } else { ICE };
                k::glow_bar(out, Rect::new(501. + i as f32 * 36., 699., 26., 4.), col, 4.);
            }
        }
        Edge::Ship => {
            for x in [14., 1263.] {
                for i in 0..5 {
                    dot(
                        out,
                        x + 1.,
                        328. + 16. * i as f32,
                        6.,
                        if i == 2 { GOLD } else { ICE },
                    );
                }
            }
        }
    }
}
