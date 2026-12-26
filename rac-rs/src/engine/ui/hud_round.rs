//! Rounds and clocks of the slanted HUD: the big clock of a timed task, the plate of the round with its rules, and the banner a new
//! round opens with. `Panel` of slot 3: `lines` = the word, "5 / 24", the clock ("" = none), the rules one per line; `fill[0]` = the
//! banner's strength; `warning` = the last seconds.
use super::hud::Panel;
use super::hud_slant::Field;
use super::prim::Prim;
use super::slant_style::{self as style, mix, Pen, Type, CYAN, FIGURE, GAP, GOLD, MUTED, NAME, NAVY, RED, WHITE};

const CLOCK: f32 = 60.;
const CLOCK_H: f32 = 86.;

fn dial(p: &mut Pen, x: f32, y: f32, r: f32, ink: super::prim::Rgba) {
    p.ring(x, y, r, NAVY.tint(0.), (r * 0.2, ink));
    p.bar(x - r * 0.1, y - r * 0.52, r * 0.2, r * 0.62, ink, 1.);
    p.bar(x - r * 0.1, y - r * 0.1, r * 0.52, r * 0.2, ink, 1.);
}

/// The clock at the top centre; `count` = what is left to do, with its word. Returns its height.
pub(super) fn clock(out: &mut Vec<Prim>, f: &Field, y: f32, a: f32, time: &str, warning: f32, count: Option<(&str, &str)>) -> f32 {
    let ink = mix(WHITE, RED, warning);
    let digits = style::width(time, CLOCK, FIGURE);
    let extra = count.map_or(0., |(word, n)| 64. + style::width(word, 26., NAME) + 16. + style::width(n, 50., FIGURE));
    let w = 104. + digits + 40. + extra;
    let mut p = f.pen(out, (f.width() - w) * 0.5, y, a);
    p.plate(w, CLOCK_H);
    if warning > 0. { p.para(-CLOCK_H * style::LEAN * 0.5 - 1., CLOCK_H - 4., w, 4., RED, warning); }
    dial(&mut p, 60., 41., 24., mix(CYAN, RED, warning));
    p.text(time, 104., 41., Type::new(CLOCK, FIGURE, ink).flat());
    if let Some((word, n)) = count {
        let x = 104. + digits + 32.;
        p.bar(x, 22., 2., 38., MUTED, 0.6);
        p.text(word, x + 30., 42., Type::new(26., NAME, GOLD).flat());
        p.text(n, w - 36., 41., Type::new(50., FIGURE, WHITE).right().flat());
    }
    CLOCK_H
}

/// How far the rounds are: "5 / 24" = four of 24 are done.
fn done(number: &str) -> f32 {
    let mut parts = number.split('/').map(|s| s.trim().parse::<f32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(now), Some(all)) if all > 1. => ((now - 1.) / all).clamp(0., 1.),
        _ => 0.,
    }
}

pub(super) fn rules(v: &Panel) -> impl Iterator<Item = &str> {
    v.lines[3].lines().filter(|l| !l.is_empty())
}

/// The clock, the round and its rules, below each other. Returns where the next plate starts.
pub(super) fn round(out: &mut Vec<Prim>, f: &Field, v: &Panel, mut y: f32) -> f32 {
    let timed = !v.lines[2].is_empty();
    if timed { y += clock(out, f, y, v.alpha, &v.lines[2], v.warning, None) + GAP * 0.5; }
    let (word, number) = (&v.lines[0], &v.lines[1]);
    let w = style::width(word, 28., NAME) + style::width(number, 40., FIGURE) + 96.;
    let mut p = f.pen(out, (f.width() - w) * 0.5, y, v.alpha);
    p.plate(w, 72.);
    p.text(word, 34., 27., Type::new(28., NAME, GOLD).flat());
    p.text(number, w - 34., 27., Type::new(40., FIGURE, WHITE).right().flat());
    p.cells(26., 51., w - 60., 8., done(number), CYAN, 10);
    y += 72. + GAP * 0.5;
    // The clock says for itself that the time is limited. While the banner stands it carries the rules.
    let list: Vec<&str> = rules(v).skip(usize::from(timed)).collect();
    if !list.is_empty() && v.fill[0] < 1. {
        let widths: Vec<f32> = list.iter().map(|l| style::width(l, 26., NAME) + 56.).collect();
        let mut x = (f.width() - widths.iter().sum::<f32>() - 12. * (list.len() - 1) as f32) * 0.5;
        for (line, w) in list.iter().zip(widths) {
            let mut p = f.pen(out, x, y, v.alpha * (1. - v.fill[0]));
            p.plate(w, 46.);
            p.text(line, w * 0.5, 21., Type::new(26., NAME, WHITE).centre().flat());
            x += w + 12.;
        }
    }
    y + if list.is_empty() { GAP * 0.5 } else { 46. + GAP }
}

/// The opening of a round, where the prompts start. Returns its height with the gap, 0 = none.
pub(super) fn banner(out: &mut Vec<Prim>, f: &Field, v: &Panel, y: f32) -> f32 {
    let a = v.fill[0];
    if a <= 0. { return 0.; }
    let (word, number) = (&v.lines[0], &v.lines[1]);
    let (ww, wn) = (style::width(word, 56., NAME), style::width(number, 92., FIGURE));
    let list: Vec<&str> = rules(v).collect();
    let longest = list.iter().map(|l| style::width(l, 38., NAME)).fold(0., f32::max);
    let gap = if word.is_empty() || number.is_empty() { 0. } else { 28. };
    let w = (ww + gap + wn).max(longest).max(380.) + 140.;
    let h = 132. + list.len() as f32 * 48.;
    let mut p = f.pen(out, (f.width() - w) * 0.5, y, v.alpha * a);
    p.soft(-120., -60., w + 240., h + 120.);
    p.plate(w, h);
    // The gold line runs out from the middle while the banner comes in.
    p.para((w - w * a) * 0.5 + h * style::LEAN * 0.5, 0., w * a, 4., GOLD, 1.);
    let x = (w - ww - gap - wn) * 0.5;
    p.text(word, x, 72., Type::new(56., NAME, GOLD).flat());
    p.text(number, x + ww + gap, 66., Type::new(92., FIGURE, WHITE).flat());
    for (i, line) in list.iter().enumerate() {
        p.text(line, w * 0.5, 134. + i as f32 * 48., Type::new(38., NAME, WHITE).centre().max(f.width() * 0.7).flat());
    }
    h + GAP * 0.5
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::hud::{scene, Frame};

    fn panel(lines: [&str; 4], fill: f32, warning: f32) -> Panel {
        Panel { alpha: 1., line_alpha: [1.; 5], lines: std::array::from_fn(|i| lines.get(i).copied().unwrap_or("").into()), fill: [fill, 0.], warning, ..Default::default() }
    }

    fn picture(p: Panel) -> Vec<String> {
        let mut f = Frame { corners: true, scale: 1., panels: Default::default(), request: [None; 3] };
        f.panels[3] = Some(p);
        f.panels[10] = Some(Panel { alpha: 1., line_alpha: [1.; 5], lines: ["Timed Round".into(), "".into(), "".into(), "".into(), "".into()], ..Default::default() });
        scene(Some(&f), None, 2560, 1440, [0.; 3]).into_iter().filter_map(|p| if let Prim::Text(t) = p { Some(t.text) } else { None }).collect()
    }

    #[test]
    fn round_clock_and_rules_are_all_there() {
        let t = picture(panel(["ROUND", "5 / 24", "00:17", "Timed Round\nNo hits allowed"], 0., 0.));
        for want in ["ROUND", "5 / 24", "00:17", "No hits allowed"] { assert!(t.iter().any(|s| s == want), "{want}: {t:?}"); }
        // The game's own notice of the same rule would say it twice.
        assert!(!t.iter().any(|s| s == "Timed Round"));
        let t = picture(panel(["ROUND", "5 / 24", "00:17", "Timed Round"], 1., 0.));
        assert_eq!(t.iter().filter(|s| *s == "Timed Round").count(), 1);
        assert_eq!(t.iter().filter(|s| *s == "5 / 24").count(), 2);
    }

    #[test]
    fn rounds_done_count_without_the_one_that_runs() {
        assert_eq!((done("1 / 24"), done("13 / 24"), done("1 / 1"), done("")), (0., 0.5, 0., 0.));
    }
}
