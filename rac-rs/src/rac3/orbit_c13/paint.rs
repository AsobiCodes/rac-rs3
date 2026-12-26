use super::Ink;
use rac_engine::ui::{
    font::FontMeasure,
    kit::{skin2 as k, text::wrap},
    orbit::paint::{self, GOLD, ICE, INK, PALE, WHITE},
    prim::{Align, FontRole, Prim, Rect, Rgba},
};

fn rule(out: &mut Vec<Prim>, cx: f32, y: f32, w: f32, col: Rgba) {
    k::glow_bar(out, Rect::new(cx - w / 2., y, w, 1.6), col, 4.);
}

fn center(
    out: &mut Vec<Prim>,
    lines: &[String],
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    max: f32,
    color: Rgba,
    a: f32,
) {
    let mut px = max;
    let rows = loop {
        let mut rows = Vec::new();
        for line in lines {
            if line.trim().is_empty() {
                rows.push(String::new())
            } else {
                rows.extend(wrap(&FontMeasure, FontRole::SemiBold, px, line, w))
            }
        }
        if px * 1.17 * rows.len() as f32 <= h || px <= 12. {
            break rows;
        }
        px -= 1.;
    };
    let step = (h / rows.len().max(1) as f32).min(px * 1.17);
    let top = y - (rows.len() as f32 - 1.) * step / 2.;
    for (i, s) in rows.iter().enumerate() {
        let cy = top + i as f32 * step;
        paint::label(
            out,
            x + 1.5,
            cy + 2.,
            w,
            px,
            INK.tint(0.94 * a),
            Align::Center,
            s,
        );
        paint::label(out, x, cy, w, px, color.tint(a), Align::Center, s);
    }
}

pub(super) fn append(out: &mut Vec<Prim>, ink: Ink) {
    match ink {
        Ink::Credit {
            lines,
            x,
            y,
            height,
            opacity,
            heading,
            trail,
        } => {
            // The moving name retains all the retail trail samples. A single
            // Orbit shadow replaces the coincident outline and title passes.
            // Keep the PAL backdrop clear between names, including the first group.
            let a = if trail { 0.085 * opacity } else { opacity };
            let color = if heading {
                GOLD
            } else if trail {
                ICE
            } else {
                WHITE
            };
            center(
                out,
                &lines,
                x,
                y,
                1080.,
                height * 0.93,
                if heading { 35. } else { 30. },
                color,
                a,
            );
        }
        Ink::Terminal { title, rows } => {
            // The minigame is a single GS plane. A full pause page replaces
            // both gold frames, while keeping the five live formatted rows.
            out.push(Prim::Backdrop { blur_px: 0., scrim: INK });
            paint::glass(out, Rect::new(220., 138., 840., 444.));
            rule(out, 640., 140., 168., GOLD);
            center(out, &[title], 640., 222., 740., 68., 52., WHITE, 1.);
            rule(out, 640., 282., 702., ICE);
            for (i, row) in rows[..4].iter().enumerate() {
                let x = if i < 2 { 465. } else { 815. };
                let y = 345. + (i % 2) as f32 * 60.;
                center(out, std::slice::from_ref(row), x, y, 324., 46., 26., if i < 2 { PALE } else { GOLD }, 1.);
            }
            rule(out, 640., 464., 702., ICE);
            center(out, &rows[4..], 640., 514., 650., 46., 26., WHITE, 1.);
        }
        Ink::Hacker { text, x, y, sx, sy } => {
            let h = 32. * sy;
            let w = (28. * text.chars().count() as f32 * sx + 68.).min(940.);
            let cx = x + w / 2. - 34.;
            let cy = y + h / 2.;
            paint::glass(out, Rect::new(cx - w / 2., cy - h / 2. - 12., w, h + 24.));
            rule(out, cx, cy + h / 2. + 12., w * 0.36, GOLD);
            center(out, &[text], cx, cy, w - 34., h + 4., h, WHITE, 1.);
        }
        Ink::Card { lines, hint: false } => {
            paint::glass(out, Rect::new(159., 156., 962., 320.));
            rule(out, 640., 156., 118., GOLD);
            center(out, &lines, 640., 316., 872., 272., 32., WHITE, 1.);
        }
        Ink::Card { lines, hint: true } => {
            center(out, &lines, 640., 530., 970., 70., 27., PALE, 1.);
            rule(out, 640., 573., 112., ICE);
        }
    }
}
