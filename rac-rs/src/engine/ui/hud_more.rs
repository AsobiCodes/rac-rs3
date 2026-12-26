//! Orbit gameplay primitives. All anchors belong to this submitted picture.
use super::*;

const REMAINING: &[Part] = &[
    Plate(0, 0, 312, 62),
    Line(18, 0, 70, 2, Rim),
    Clock(18, 15, 32),
    Label(62, 31, 116, 36, 0, White),
    Line(192, 13, 1, 36, Muted),
    Line(210, 24, 16, 2, Gold),
    Line(210, 30, 16, 2, Gold),
    Line(210, 36, 16, 2, Gold),
    Label(235, 31, 60, 30, 1, Gold),
];
const TOKENS: &[Part] = &[
    Plate(0, 0, 232, 58),
    Line(16, 0, 72, 2, Gold),
    Label(16, 29, 69, 20, 1, Gold),
    Label(94, 29, 121, 30, 0, White),
];
const BOSS: &[Part] = &[
    Plate(0, 0, 260, 34),
    Meter(12, 14, 177, 6, 0, Gold),
    Label(199, 17, 51, 21, 0, White),
];
const DUEL: &[Part] = &[
    Plate(0, 0, 274, 64),
    Label(14, 18, 110, 18, 0, Rim),
    Label(150, 18, 110, 18, 1, Gold),
    Meter(14, 36, 109, 7, 0, Rim),
    Meter(149, 36, 109, 7, 1, Gold),
    Label(12, 53, 247, 14, 2, White),
];

fn orbit_banner(out: &mut Vec<Prim>, p: &Panel, anchor: [f32; 2], k: f32, slot: usize) {
    let n = p.lines.iter().take_while(|line| !line.is_empty()).count();
    if n == 0 {
        return;
    }
    let longest = p.lines.iter().map(String::len).max().unwrap_or(0) as i16;
    let cap = p.keycap.as_ref().map(|s| (s.len() as i16 * 12 + 18).max(32))
        .unwrap_or(if p.button.is_some() { 28 } else { 0 });
    let inset = if cap == 0 { 0 } else { cap + 10 };
    let width = (longest * 12 + 84 + inset).clamp(260, 920);
    let height = 24 + n as i16 * 27;
    let x = anchor[0] - width as f32 * k / 2.;
    let y = anchor[1] - height as f32 * k / 2.;
    let paint = Paint {
        style: Style::default(),
        x,
        y,
        k,
    };
    let accent = if slot == 10 || slot == 19 { Rim } else { Gold };
    paint.draw(
        out,
        &[
            Plate(0, 0, width, height),
            Line(20, 0, width / 3, 2, accent),
            Line(14, 13, 3, height - 26, accent),
        ],
        p,
    );
    let cx = x + 26. * k;
    let cy = y + 25. * k;
    let ink = paint.ink(Rim, p).tint(p.alpha);
    if let Some(kind) = p.button {
        out.push(Prim::Glyph { rect: Rect::new(cx, cy-14.*k, 28.*k, 28.*k), kind, colour: ink });
    } else if let Some(key) = &p.keycap {
        let w = cap as f32 * k;
        out.push(Prim::RRect { rect: Rect::new(cx, cy-13.*k, w, 26.*k), radius: 5.*k,
            fill: paint.ink(Dark, p).tint(p.alpha), border: Some(Border { width: k, colour: ink }) });
        out.push(Prim::Text(TextRun { x: cx+w*0.5, y: cy, px: 18.*k, max_w: w-6.*k,
            track: 0., text: key.clone(), align: Align::Center, colour: ink, role: FontRole::SemiBold }));
    }
    for (i, s) in p.lines[..n].iter().enumerate() {
        out.push(Prim::Text(TextRun {
            x: anchor[0] + (3. + inset as f32 * 0.5) * k,
            y: y + (25. + 27. * i as f32) * k,
            px: if i == 0 { 23. * k } else { 21. * k },
            max_w: (width - 52 - inset) as f32 * k,
            track: 0.,
            text: s.clone(),
            align: Align::Center,
            colour: paint
                .ink(if i == 0 { White } else { accent }, p)
                .tint(p.line_alpha[i]),
            role: FontRole::SemiBold,
        }));
    }
}

// Blips and player icon are still DIRECT. Keep the centre clear even though
// the Orbit pass is submitted later than the PAL contact layer.
fn surround(out: &mut Vec<Prim>, r: Rect, k: f32) {
    let s = Style::default();
    let clear = Rgba::rgb(0).tint(0.);
    let edge = colour(s.rim);
    out.push(Prim::Chamfer {
        rect: r,
        cut: r.h * 0.19,
        top: clear,
        bottom: clear,
        border: Some(Border {
            width: 1.6 * k,
            colour: edge.tint(0.9),
        }),
        glow: None,
    });
    for j in 0..2 {
        let cy = r.y + j as f32 * r.h;
        let cx = r.x + j as f32 * r.w;
        for i in -1..=1 {
            let a = if i == 0 { 12. } else { 5. };
            let dx = i as f32 * 16. * k;
            for rect in [
                Rect::new(r.x + r.w / 2. + dx - a * k / 2., cy - k, a * k, 2. * k),
                Rect::new(cx - k, r.y + r.h / 2. + dx - a * k / 2., 2. * k, a * k),
            ] {
                out.push(Prim::RRect {
                    rect,
                    radius: 0.,
                    fill: if i == 0 { colour(s.spark) } else { edge },
                    border: None,
                });
            }
        }
    }
}

// Lay out the accepted notices together. Source anchors alone do not account
// for the top clearance, multi-line heights or HUD scale.
pub(super) fn notices(out: &mut Vec<Prim>, slots: &[Option<Panel>], [l,t,w,h]: [f32;4], k: f32) {
    let mut list = Vec::new();
    for (i, p) in slots.iter().enumerate() {
        let Some(p) = p else { continue };
        let n = p.lines.iter().take_while(|line| !line.is_empty()).count();
        // Both the upper interaction prompt and the lower award use the
        // live anchor, exact translated lines and alpha of this presentation.
        let wanted = p.anchor[1] * h;
        list.push((wanted, 30. + n as f32 * 27., i, p));
    }
    if list.is_empty() { return; }
    list.sort_by(|a,b| a.0.total_cmp(&b.0));
    let total = list.iter().map(|r| r.1).sum::<f32>();
    let top = (108. * k).min(h * 0.18);
    let bottom = h - (88. * k).min(h * 0.15);
    let k = k.min((bottom - top) / total);
    let mut remaining = total * k;
    let mut cursor = top;
    for (wanted, height, i, p) in list {
        let dy = height * k;
        let y = (wanted - dy * 0.5).max(cursor).min(bottom - remaining);
        orbit_banner(out, p, [l + w * p.anchor[0], t + y + dy * 0.5], k, i + 6);
        cursor = y + dy;
        remaining -= dy;
    }
}

pub(super) fn draw(out: &mut Vec<Prim>, i: usize, p: &Panel, view: [f32; 4], k: f32, [toast, splits]: [f32; 2]) {
    let [l, t, w, h] = view;
    let cx = l + w * p.anchor[0];
    let cy = t + h * p.anchor[1];
    let (x, y, scale, parts) = match i {
        19 => {
            orbit_banner(out, p, [cx, cy], k, i);
            return;
        }
        11 => {
            controls::actions(out, p, l + 22. * k, t + h - 24. * k - splits, k);
            return;
        }
        12 => {
            surround(
                out,
                Rect::new(cx - w * 0.102, cy - h * 0.12, w * 0.204, h * 0.24),
                k,
            );
            return;
        }
        13 => (l + w / 2. - 156. * k, t + h - 82. * k, k, REMAINING),
        14 => (l + w / 2. - 114. * k, t + 20. * k, k, TIMER),
        15 => (l + w - 252. * k, t + 20. * k + toast, k, TOKENS),
        16 | 17 => {
            let k = k.min(w * 0.245 / 260.);
            (cx - 117. * k, cy - 17. * k, k, BOSS)
        }
        18 => (l + w / 2. - 137. * k, t + 135. * k, k, DUEL),
        20 | 21 => {
            let side = if i == 20 { 26. } else { 18. } * k;
            let col = colour(if i == 20 {
                Style::default().spark
            } else {
                Style::default().rim
            });
            out.push(Prim::Chamfer {
                rect: Rect::new(cx - side / 2., cy - side / 2., side, side),
                cut: side * 0.32,
                top: col.tint(0.),
                bottom: col.tint(0.),
                border: Some(Border {
                    width: 2. * k,
                    colour: col.tint(p.alpha),
                }),
                glow: None,
            });
            return;
        }
        _ => return,
    };
    Paint {
        style: Style::default(),
        x,
        y,
        k: scale,
    }
    .draw(out, parts, p);
}
