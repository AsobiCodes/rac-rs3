//! The rarer parts of the slanted HUD: radar, prompts and notes, boss and duel bars, timers and counters, hull and cannon controls.
use super::hud::{Live, Panel};
use super::hud_slant::{side, Field};
use super::instruments::{Mark, Rail, RailKind, Sign};
use super::popup;
use super::prim::Prim;
use super::retail_text::Span;
use super::shapes::Shape;
use super::slant_style::{self as style, mix, Binding, Pen, Type, CYAN, FIGURE, GAP, GOLD, LEAN, MARGIN, MUTED, NAME, NAVY, PLATE, PLATE_ALPHA, RED, WHITE};
use super::instruments::Radar;

type Panels = [Option<Panel>; 22];

/// Where prompts start when nothing stands at the top.
const PROMPT_Y: f32 = 241.;

pub(super) fn radar(mut p: Pen, live: &Live, r: &Radar) {
    const W: f32 = 300. - H * LEAN;
    const H: f32 = 210.;
    let (cx, cy) = (300. * 0.5, H * 0.5);
    p.para(0., 0., W, H, PLATE, 0.66);
    p.para(H * LEAN - 4. * LEAN, 0., W, 4., CYAN, 1.);
    p.para(cx - H * LEAN * 0.5 - 1., 0., 2., H, CYAN, 0.2);
    p.para(H * LEAN * 0.5, cy - 1., W, 2., CYAN, 0.2);
    // The game's own field (a share of its picture) laid onto the plate: straight ahead follows the plate's lean.
    let place = |at: [f32; 2]| {
        let [u, v]: [f32; 2] = std::array::from_fn(|i| ((at[i] - r.centre[i]) / r.radius[i].max(1e-4)).clamp(-0.94, 0.94));
        (cx + u * W * 0.5 - v * H * LEAN * 0.5, cy + v * H * 0.5)
    };
    for c in &live.contacts {
        let (x, y) = place(c.at);
        match c.sign {
            Sign::Enemy => p.ring(x, y, 7.5, RED.tint(c.alpha), (2.5, NAVY.tint(c.alpha))),
            Sign::Friend | Sign::Goal => {
                let (ink, side) = if c.sign == Sign::Goal { (GOLD, 32.) } else { (CYAN, 24.) };
                p.sign(Shape::DiamondRim, x, y, side, 0., NAVY, c.alpha);
                p.sign(Shape::Diamond, x, y, side, 0., ink, c.alpha);
            }
        }
    }
    if let Some(m) = &live.heading {
        let (x, y) = place([m.rect[0], m.rect[1]]);
        let a = m.ink.a as f32 / 255.;
        let (s, c) = m.angle.sin_cos();
        let turn = (s + LEAN * c).atan2(c) / std::f32::consts::TAU;
        p.sign(Shape::ArrowRim, x, y, 32., turn, NAVY, a);
        p.sign(Shape::Arrow, x, y, 32., turn, WHITE, a);
    }
}

/// The column above the health: the vehicle's hull and its controls. `foot` = where the next plate may end.
pub(super) fn left(out: &mut Vec<Prim>, f: &Field, panels: &Panels, foot: &mut f32) {
    if let Some(p) = panels[4].as_ref().filter(|p| p.alpha > 0.) {
        let pen = f.pen(out, MARGIN + side(62.), *foot - 62., p.alpha);
        bar(pen, &p.lines[0], p.fill[0], mix(CYAN, RED, p.warning), &p.lines[1]);
        *foot -= 62. + GAP;
    }
    if let Some(p) = panels[11].as_ref().filter(|p| p.alpha > 0.) {
        cannon(f.pen(out, MARGIN, *foot - 208., p.alpha), p);
        *foot -= 208. + GAP;
    }
}

/// "HULL" / "BOSS" plate, 470 x 62: word, cells, percent.
fn bar(mut p: Pen, word: &str, share: f32, ink: super::prim::Rgba, value: &str) {
    p.plate(470., 62.);
    p.text(word, 30., 30., Type::new(26., NAME, GOLD).max(58.).flat());
    p.cells(94., 22., 268., 16., share, ink, 10);
    p.text(value, 442., 30., Type::new(30., FIGURE, WHITE).right().flat());
}

/// A count with its picture in the weapon's corner (what the giant Clank throws).
pub(super) fn tally(out: &mut Vec<Prim>, f: &Field, count: &str, sign: &Option<Mark>) {
    let a = sign.map_or(1., |m| m.ink.a as f32 / 255.);
    let w = style::width(count, 60., FIGURE) + 190.;
    let mut p = f.pen(out, f.width() - MARGIN - w - side(92.), f.height() - MARGIN - 92., a);
    p.plate(w, 92.);
    if let Some(id) = sign.and_then(|m| m.image) { p.picture(id, 34., 2., 84., 84., 1., false); }
    p.text(count, w - 34., 44., Type::new(60., FIGURE, WHITE).right().flat());
}

fn percent(share: f32) -> String {
    let n = if share <= 0. { 0. } else if share >= 1. { 100. } else { (share * 100.).round().clamp(1., 99.) };
    format!("{n:.0}%")
}

fn seen(r: &Rail) -> f32 {
    r.opacity.into_iter().fold(0., f32::max).min(1.)
}

fn duel(mut p: Pen, l: &Rail, r: &Rail) {
    p.plate(620., 76.);
    p.a = seen(l);
    let pic = |r: &Rail| r.portrait.as_ref().and_then(|m| Some((m.image?, m.ink.a as f32 / 255.)));
    let side = |p: &mut Pen, r: &Rail, x: f32, bar_x: f32| {
        if let Some((id, a)) = pic(r) { p.picture(id, x, 6., 60., 60., a, false); }
        p.cells(bar_x, 28., 200., 16., r.fraction, if r.reverse { GOLD } else { CYAN }, 8);
    };
    side(&mut p, l, 26., 98.);
    p.a = seen(r);
    side(&mut p, r, 620. - 86., 620. - 98. - 200.);
}

fn clock(p: &mut Pen, x: f32, y: f32) {
    p.ring(x, y, 17.75, NAVY.tint(0.), (3.5, CYAN));
    p.bar(x - 1.75, y - 9., 3.5, 10.75, CYAN, 1.);
    p.bar(x - 1.75, y - 1.75, 9., 3.5, CYAN, 1.);
}

fn timer(mut p: Pen, w: f32, v: &Panel) {
    p.plate(w, 62.);
    clock(&mut p, 48., 30.);
    p.text(&v.lines[0], 78., 30., Type::new(38., FIGURE, mix(WHITE, RED, v.warning)).flat());
}

fn pair_width(a: &str, b: &str) -> f32 {
    style::width(a, 24., NAME) + style::width(b, 34., FIGURE) + 80.
}

fn pair(mut p: Pen, w: f32, a: &str, b: &str) {
    p.plate(w, 56.);
    p.text(a, 30., 27., Type::new(24., NAME, GOLD).flat());
    p.text(b, w - 30., 27., Type::new(34., FIGURE, WHITE).right().flat());
}

/// The column at the top centre, then the prompts and notes below it.
pub(super) fn centre(out: &mut Vec<Prim>, f: &Field, panels: &Panels, live: Option<&Live>) {
    let mid = f.width() * 0.5;
    let mut y = MARGIN;
    let shown = |i: usize| panels[i].as_ref().filter(|p| p.alpha > 0.);
    for i in [5, 13] {
        let Some(p) = shown(i) else { continue };
        let left = (i == 13).then_some((&*p.lines[2], &*p.lines[1]));
        y += super::hud_round::clock(out, f, y, p.alpha, &p.lines[0], p.warning, left) + GAP;
    }
    if let Some(p) = shown(14) {
        let w = style::width(&p.lines[0], 38., FIGURE) + 108.;
        timer(f.pen(out, mid - w * 0.5, y, p.alpha), w, p);
        y += 62. + GAP;
    }
    if let Some(p) = shown(3) { y = super::hud_round::round(out, f, p, y); }
    let rails = live.map_or(&[][..], |l| &l.rails[..]);
    let duels: Vec<&Rail> = rails.iter().filter(|r| r.kind == RailKind::Duel).collect();
    if let [l, r] = duels[..] {
        duel(f.pen(out, mid - 310., y, seen(l).max(seen(r))), l, r);
        y += 76. + GAP;
    }
    for r in rails.iter().filter(|r| r.kind != RailKind::Duel || duels.len() != 2) {
        if seen(r) <= 0. { continue }
        if r.kind != RailKind::Boss {
            // A gauge without a name (the giant Clank's): only while there is something in it.
            if r.fraction <= 0. { continue }
            let mut p = f.pen(out, mid - 170., y, seen(r));
            p.plate(340., 44.);
            p.cells(36., 13., 268., 14., r.fraction, GOLD, 10);
            y += 44. + GAP;
            continue;
        }
        bar(f.pen(out, mid - 235., y, seen(r)), live.map_or("", |l| &l.word), r.fraction, RED, &percent(r.fraction));
        y += 62. + GAP;
    }
    if let Some(p) = shown(15) {
        let (word, value) = (&p.lines[1], &p.lines[0]);
        let w = pair_width(word, value);
        pair(f.pen(out, mid - w * 0.5, y, p.alpha), w, word, value);
        y += 56. + GAP;
    }
    if let Some(p) = shown(3) {
        let from = y.max(PROMPT_Y);
        let h = super::hud_round::banner(out, f, p, from);
        if h > 0. { y = from + h; }
    }
    notes(out, f, panels, y);
}

struct Note<'a> {
    panel: &'a Panel,
    lines: usize,
    w: f32,
    h: f32,
    k: f32,
    lower: bool,
    heading: bool,
}

/// The first of several lines is a heading when it is a sentence of its own ("Mission Accomplished!"), not the start of a longer one.
fn heading(lines: &[String]) -> bool {
    lines.len() > 1 && lines[0].trim_end().ends_with(['!', ':', '.', '?']) && !lines[0].trim_end().ends_with("...")
}

/// Line `i` of a note as it is written.
fn row(n: &[String], i: usize, heading: bool) -> (String, Type) {
    let line = n[i].trim();
    if heading && i == 0 { (line.to_uppercase(), popup::heading()) } else { (line.into(), popup::body()) }
}

fn binding(p: &Panel) -> Option<Binding> {
    p.button.map(Binding::Pad).or_else(|| p.keycap.clone().map(Binding::Key))
}

fn notes(out: &mut Vec<Prim>, f: &Field, panels: &Panels, stack: f32) {
    let room = f.width() - 2. * MARGIN - 40.;
    let mut list = Vec::new();
    for p in panels[6..=10].iter().flatten() {
        let lines = p.lines.iter().take_while(|l| !l.is_empty()).count();
        if lines == 0 || p.alpha <= 0. { continue }
        // The round's plate or banner says it already ("Timed Round").
        if lines == 1 && panels[3].as_ref().is_some_and(|r| super::hud_round::rules(r).any(|t| t == p.lines[0].trim())) { continue }
        let cap = binding(p).map_or(0., |b| Pen::cap_width(&b, popup::CAP) + 14.);
        let heading = binding(p).is_none() && heading(&p.lines[..lines]);
        let text = (0..lines).map(|i| row(&p.lines, i, heading)).map(|(l, t)| style::width(&l, t.px, t.role)).fold(0., f32::max);
        let k = (room / (text + cap + 2. * popup::PAD)).min(1.);
        list.push(Note { panel: p, lines, w: (text + cap) * k + 2. * popup::PAD, h: popup::LINE + popup::PITCH * (lines - 1) as f32 - if heading { 12. } else { 0. }, k, lower: p.anchor[1] > 0.5, heading });
    }
    list.sort_by(|a, b| a.panel.anchor[1].total_cmp(&b.panel.anchor[1]));
    let mut y = stack.max(PROMPT_Y);
    for n in list.iter().filter(|n| !n.lower) {
        note(out, f, n, y);
        y += n.h + GAP * 0.5;
    }
    let lower: Vec<_> = list.iter().filter(|n| n.lower).collect();
    let total: f32 = lower.iter().map(|n| n.h + GAP * 0.5).sum();
    if let Some(first) = lower.first() {
        y = y.max((first.panel.anchor[1] * f.height() - first.h * 0.5).min(f.height() - 176. - total));
    }
    for n in lower {
        note(out, f, n, y);
        y += n.h + GAP * 0.5;
    }
}

fn note(out: &mut Vec<Prim>, f: &Field, n: &Note, y: f32) {
    let mut p = f.pen(out, (f.width() - n.w) * 0.5, y, n.panel.alpha);
    p.plate(n.w, n.h);
    let mut x = popup::PAD;
    let mut at = if n.heading { 23. } else { popup::LINE * 0.5 - 2. };
    if let Some(b) = binding(n.panel) {
        x += p.cap(&b, x, at, popup::CAP) + 14.;
    }
    let mid = (x + n.w - popup::PAD) * 0.5;
    for i in 0..n.lines {
        let (line, t) = row(&n.panel.lines, i, n.heading);
        p.text(&line, mid, at, Type { px: t.px * n.k, ..t }.centre().flat().fade((n.panel.line_alpha[i] / n.panel.alpha).min(1.)));
        at += if n.heading && i == 0 { 32. } else { popup::PITCH };
    }
}

/// Weapons of a turret and how to leave it: two figures above, three bindings below.
fn cannon(mut p: Pen, v: &Panel) {
    const W: f32 = 520.;
    const H: f32 = 208.;
    p.bar(0., 0., W, H, PLATE, PLATE_ALPHA);
    p.bar(0., H - 4., W, 4., CYAN, 1.);
    let fade = |i: usize| v.line_alpha[i];
    p.text(&v.lines[2], 28., 28., Type::new(26., NAME, GOLD).max(225.).flat().fade(fade(2)));
    p.text(&v.lines[3], W - 26., 28., Type::new(26., NAME, MUTED).right().max(225.).flat().fade(fade(3)));
    p.bar(28., 50., W - 54., 2., MUTED, 0.3);
    let bind = |s: &Option<Span>| match s {
        Some(Span::Key(k)) => Some(Binding::Key(k.clone())),
        Some(Span::Pad(k)) => Some(Binding::Pad(*k)),
        _ => None,
    };
    let caps: Vec<_> = v.actions.iter().map(bind).collect();
    let wide = caps.iter().flatten().map(|b| Pen::cap_width(b, 34.)).fold(0., f32::max);
    for (row, line) in [0, 1, 4].into_iter().enumerate() {
        let y = 79. + row as f32 * 46.;
        if let Some(b) = &caps[row] {
            p.cap(b, 28. + (wide - Pen::cap_width(b, 34.)) * 0.5, y, 34.);
        }
        let x = 28. + if wide > 0. { wide + 16. } else { 0. };
        p.text(&v.lines[line], x, y, Type::new(28., FIGURE, WHITE).max(W - 26. - x).flat().fade(fade(line)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_heading_is_a_sentence_of_its_own() {
        let is = |a: &str, b: &str| heading(&[a.into(), b.into()]);
        assert!(is("Mission Accomplished!", "Reward: 15000 bolts"));
        assert!(!is("The Gadgetron Splitter Rifle is the", "galaxy's most powerful weapon."));
        assert!(!is("Wait...", "what?"));
        assert!(!heading(&["Continue point!".into()]));
    }
}
