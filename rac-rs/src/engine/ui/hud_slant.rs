//! The slanted HUD: weapon at the lower right, health at the lower left, radar at the upper left, bolts at the upper right, everything
//! else in one column at the top centre (`hud_slant_more.rs`). Lengths are pixels of a 1440 high picture (`slant_style.rs`).
use super::hud::{Frame, Live, Panel};
use super::kit::Scale;
use super::prim::{Prim, Rgba};
use super::shapes::Shape;
use super::slant_style::{self as style, level_text, mix, Pen, Type, CHIP_INK, CYAN, FIGURE, GOLD, LEAN, MARGIN, MUTED, NAME, NAVY, PLATE, RED, WHITE};

/// The game paints its radar at two fifths of full strength.
const RADAR_FULL: f32 = 0.39;

/// The field the groups stand in: its corners in design units and the design units per pixel of the 1440 high picture.
#[derive(Clone, Copy)]
pub(super) struct Field {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub u: f32,
}

impl Field {
    pub fn new(corners: bool, size: f32, width: u32, height: u32, bar: f32) -> Field {
        let sc = Scale::fit(width, height);
        let (w, h) = (sc.win_w / sc.s, sc.win_h / sc.s);
        let inset = if corners { 0. } else { bar * h };
        let span = if corners { w } else { w.min((h - 2. * inset) * 4. / 3.) };
        let left = (w - span) * 0.5 - sc.ox / sc.s;
        let top = inset - sc.oy / sc.s;
        // Two groups of 320 and the radar beside the prompts must fit a narrow window.
        let u = ((h - 2. * inset) / 1440. * size).min(span / 1100.);
        Field { left, right: left + span, top, bottom: top + h - 2. * inset, u }
    }
    pub fn centre(&self) -> f32 {
        (self.left + self.right) * 0.5
    }
    /// The field's height in pixels of the 1440 high picture.
    pub fn height(&self) -> f32 {
        (self.bottom - self.top) / self.u
    }
    pub fn width(&self) -> f32 {
        (self.right - self.left) / self.u
    }
    /// A painter whose corner is `x`, `y` pixels from the field's upper left corner.
    pub fn pen<'a>(&self, out: &'a mut Vec<Prim>, x: f32, y: f32, a: f32) -> Pen<'a> {
        Pen { out, x: self.left + x * self.u, y: self.top + y * self.u, u: self.u, a }
    }
}

pub(super) fn scene(frame: Option<&Frame>, live: Option<&Live>, width: u32, height: u32, [toast, box_left, bar]: [f32; 3]) -> Vec<Prim> {
    let mut out = Vec::with_capacity(160);
    let Some((corners, size)) = frame.map(|f| (f.corners, f.scale)).or(live.map(|l| (l.corners, l.scale))) else { return out };
    let f = Field::new(corners, size, width, height, bar);
    // The clearances count from the window's edge, the groups from the field's.
    let share = |v: f32| ((v - if corners { 0. } else { bar }).max(0.) * (f.bottom - f.top) / f.u / (1. - if corners { 0. } else { 2. * bar }).max(0.1)).max(0.);
    let (toast, box_left) = (share(toast), share(box_left));
    let (w, h) = (f.width(), f.height());
    let none: [Option<Panel>; 22] = [const { None }; 22];
    let panels = frame.map_or(&none, |f| &f.panels);
    if let Some(p) = &panels[0] {
        weapon(f.pen(&mut out, w - MARGIN - 320., h - MARGIN - 156., p.alpha), p);
    }
    let mut foot = h - if box_left > 0. { (box_left + style::GAP).max(MARGIN) } else { MARGIN };
    if let Some(p) = &panels[1] {
        health(f.pen(&mut out, MARGIN, foot - 112., p.alpha), p);
        foot -= 112. + style::GAP;
    }
    super::hud_slant_more::left(&mut out, &f, panels, &mut foot);
    if let Some(p) = &panels[2] {
        bolts(f.pen(&mut out, w - MARGIN, if toast > 0. { toast + style::GAP } else { 0. }.max(MARGIN), 1.), p);
    }
    if let Some((l, r)) = live.and_then(|l| Some((l, l.radar.as_ref()?))) {
        super::hud_slant_more::radar(f.pen(&mut out, MARGIN, MARGIN, (r.opacity.into_iter().fold(0., f32::max) / RADAR_FULL).min(1.)), l, r);
    }
    if let Some((count, sign)) = live.and_then(|l| l.tally.as_ref()).filter(|_| panels[0].is_none()) {
        super::hud_slant_more::tally(&mut out, &f, count, sign);
    }
    super::hud_slant_more::centre(&mut out, &f, panels, live);
    out
}

/// How red a part is: `pulse` = the game's own. It pulses back to nothing, but at 15 % and less the part stays red.
fn low(share: f32, pulse: f32) -> f32 {
    if share <= 0.15 { 0.88 + 0.12 * pulse } else { pulse }
}

/// "now / max" (or one figure) with the gold slash. Returns the parts.
fn pair(line: &str) -> (&str, &str) {
    line.split_once('/').map_or((line.trim(), ""), |(a, b)| (a.trim(), b.trim()))
}

fn slash(p: &mut Pen, x: f32, y: f32, ink: Rgba) {
    p.para(x - 7., y, 4., 23., ink, 1.);
}

fn weapon(mut p: Pen, v: &Panel) {
    const W: f32 = 320.;
    let has = !v.lines[2].is_empty();
    let (now, max) = pair(&v.lines[2]);
    let empty = has && now == "0";
    let share = now.parse::<f32>().ok().zip(max.parse::<f32>().ok()).map_or(0., |(a, b)| if b > 0. { a / b } else { 0. });
    let warn = if empty { 1. } else if max.is_empty() { v.warning } else if has { low(share, v.warning) } else { 0. };
    p.soft(-150., -95., 620., 370.);
    // The name and the level sign come and go on their own.
    let sign = v.line_alpha[1].min(v.line_alpha[0]);
    let a = p.a;
    p.a = a * sign;
    if sign > 0. {
        let level = level_text(&v.lines[1]);
        let chip = if level.is_empty() { 0. } else { style::width(&level, 26., FIGURE) + 26. };
        if chip > 0. {
            p.para(W - chip - 9., 0., chip, 34., mix(GOLD, Rgba::rgb(0xffffff), v.flash), 1.);
            p.text(&level, W - chip * 0.5 - 4., 17., Type::new(26., FIGURE, CHIP_INK).centre().flat());
        }
        p.text(&v.lines[0], W - chip - 24., 17., Type::new(28., NAME, WHITE).right().max(W + 60. - chip - 24.));
    }
    p.a = a;
    icon(&mut p, v, 0, -12., 9., 144., if empty { 0.45 } else { 1. }, true);
    if has {
        let ink = |c| mix(c, RED, warn);
        let second = style::width(max, 30., FIGURE);
        let end = if max.is_empty() { W } else { W - second - 17. };
        if !max.is_empty() {
            p.text(max, W, 102., Type::new(30., FIGURE, ink(MUTED)).right());
            slash(&mut p, W - second - 7., 91., ink(GOLD));
            p.cells(0., 130., W - 4., 12., share, ink(WHITE), 10);
        }
        p.text(now, end, 88., Type::new(71., FIGURE, ink(WHITE)).right().max(end - 126.));
    }
    let last = v.fill[0] >= 0.9995 && v.flash == 0.;
    p.line(0., if has && !max.is_empty() { 150. } else { 134. }, W - 4., v.fill[0], last, v.flash);
    for i in 1..3 {
        if v.icons[i].is_none() || v.icon_weight[i] <= 0. || sign <= 0. { continue }
        let x = W - 218. + (i - 1) as f32 * 104.;
        // They come and go with the name.
        p.a = a * sign;
        p.para(x, -86., 92., 68., PLATE, if i == 1 { 0.78 } else { 0.62 });
        p.para(x, -20., 92., 2., CYAN, 0.7);
        icon(&mut p, v, i, x + 20., -89., 72., if i == 1 { 0.95 } else { 0.65 }, false);
        p.a = a;
    }
}

/// The weapon's picture, or its name while the pictures are still being made.
#[allow(clippy::too_many_arguments)]
fn icon(p: &mut Pen, v: &Panel, i: usize, x: f32, y: f32, w: f32, a: f32, shadow: bool) {
    let Some(id) = v.icons[i] else { return };
    let a = if i == 0 { a * v.icon_weight[i] } else { a };
    if super::images::has(id) {
        p.picture(id, x, y, w, w, a, shadow);
    } else {
        p.text(&v.icon_names[i], x + w * 0.5, y + w * 0.5, Type::new(24., NAME, GOLD).centre().max(w - 14.).fade(a));
    }
}

fn health(mut p: Pen, v: &Panel) {
    const W: f32 = 315.;
    let (now, max) = pair(&v.lines[0]);
    let warn = low(v.fill[0], v.warning);
    let main = mix(CYAN, RED, warn);
    p.soft(-150., -95., 620., 320.);
    p.para(0., 16., 46., 46., main, 1.);
    p.bar(25.2, 25., 9.6, 28., NAVY, 1.);
    p.bar(16., 34.2, 28., 9.6, NAVY, 1.);
    let ink = |c| mix(c, RED, warn);
    let end = 76. + p.text(now, 76., 39., Type::new(66., FIGURE, ink(WHITE)));
    if v.vehicle_percent {
        p.text("%", end + 6., 51., Type::new(30., FIGURE, ink(MUTED)));
        p.text(&v.lines[2], W, 51., Type::new(26., NAME, GOLD).right());
    } else {
        slash(&mut p, end + 13., 40., ink(GOLD));
        p.text(max, end + 20., 51., Type::new(30., FIGURE, ink(MUTED)));
    }
    p.cells(0., 82., W, 16., v.fill[0], main, 10);
    // A reserve gauge shares the experience row, keeping the panel's
    // footprint, opacity and clearance from the messages above it.
    if let Some(reserve) = v.extra {
        let split = W * 0.75;
        p.line(0., 106., split - 9., v.fill[1], false, 0.);
        p.cells(split, 106., W - split, 6., reserve, CYAN, 3);
    } else {
        p.line(0., 106., W, v.fill[1], false, 0.);
    }
}

fn thousands(s: &str) -> String {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) { return s.into() }
    let mut out = String::with_capacity(s.len() + 4);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 { out.push(',') }
        out.push(c);
    }
    out
}

/// `p` stands at the right end of the group.
fn bolts(mut p: Pen, v: &Panel) {
    p.a = v.alpha;
    p.soft(-420., -90., 560., 260.);
    p.para(-52., 0., 40., 40., GOLD, 1.);
    p.sign(Shape::Nut, -26., 20., 32., 0., CHIP_INK, 1.);
    p.text(&thousands(&v.lines[0]), -62., 20., Type::new(44., FIGURE, WHITE).right());
    p.a = 1.;
    let mut y = 62.;
    for i in 1..4 {
        if v.lines[i].is_empty() || v.line_alpha[i] <= 0. { continue }
        p.text(&thousands_of_gain(&v.lines[i]), -62., y, Type::new(30., FIGURE, GOLD).right().fade(v.line_alpha[i]));
        y += 36.;
    }
}

fn thousands_of_gain(s: &str) -> String {
    let cut = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    format!("{}{}", &s[..cut], thousands(s[cut..].trim_end()))
}

/// Extra room a leaning plate of height `h` needs on each side.
pub(super) fn side(h: f32) -> f32 {
    h * LEAN * 0.5
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::prim::Rect;

    fn frame() -> Frame {
        let mut f = Frame { corners: true, scale: 1., panels: Default::default(), request: [None; 3] };
        let one = |lines: &[&str]| Panel { alpha: 1., line_alpha: [1.; 5], icon_weight: [1.; 3], lines: std::array::from_fn(|i| lines.get(i).copied().unwrap_or("").into()), ..Default::default() };
        f.panels[0] = Some(one(&["N90 Hurricane", "50", "243 / 300"]));
        f.panels[1] = Some(one(&["58 / 58", "V3"]));
        f.panels[2] = Some(one(&["647119"]));
        f
    }

    /// Where the solid plates and lines (not the soft spots) reach in window pixels.
    fn reach(w: u32, h: u32) -> [f32; 4] {
        let sc = Scale::fit(w, h);
        let mut e = [f32::MAX, f32::MAX, 0f32, 0f32];
        for p in super::super::hud::scene(Some(&frame()), None, w, h, [0.; 3]) {
            let Prim::Slant { rect, lean, blur, .. } = p else { continue };
            if blur > 0. { continue }
            let r = sc.to_window(Rect::new(rect.x, rect.y, rect.w + rect.h * lean, rect.h));
            e = [e[0].min(r.x), e[1].min(r.y), e[2].max(r.right()), e[3].max(r.bottom())];
        }
        [e[0], e[1], w as f32 - e[2], h as f32 - e[3]]
    }

    #[test]
    fn the_same_distance_to_every_edge_in_every_window() {
        for (w, h) in [(2560, 1440), (3440, 1440), (1920, 1440), (1280, 720)] {
            let k = h as f32 / 1440.;
            for d in reach(w, h) {
                assert!((d / k - 56.).abs() < 2., "{w} x {h}: {d}");
            }
        }
    }

    #[test]
    fn low_stays_red_between_two_pulses() {
        assert!(low(0.15, 0.) >= 0.7 && low(0.03, 1.) == 1. && low(0.16, 0.) == 0.);
    }

    #[test]
    fn a_number_of_the_mod_reads_as_a_level() {
        let out = super::super::hud::scene(Some(&frame()), None, 2560, 1440, [0.; 3]);
        assert!(out.iter().any(|p| matches!(p, Prim::Text(t) if t.text == "LV 50")));
        assert!(out.iter().any(|p| matches!(p, Prim::Text(t) if t.text == "647,119")));
    }
}
