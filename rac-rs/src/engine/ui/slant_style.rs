//! The look of the slanted HUD in one place: colours, lean, fonts, spacing, and `Pen`, which draws its parts. All lengths are pixels
//! of a 1440 high picture (`Pen::u` turns them into the design units of the draw list). Also meant for later scenes in this language.
use super::font::FontSet;
use super::prim::{Align, Border, FontRole, GlyphKind, Prim, Rect, Rgba, TextRun};
use super::shapes::Shape;
use super::theme;

pub const WHITE: Rgba = Rgba::rgb(0xf5fbff);
pub const CYAN: Rgba = Rgba::rgb(0x4ae8ff);
pub const GOLD: Rgba = Rgba::rgb(0xffb83d);
/// The second figure of a pair ("/300").
pub const MUTED: Rgba = Rgba::rgb(0x9fb9cb);
pub const RED: Rgba = Rgba::rgb(0xff6558);
/// Dark signs on a coloured chip.
pub const NAVY: Rgba = Rgba::rgb(0x050b1f);
/// Text on a gold chip.
pub const CHIP_INK: Rgba = Rgba::rgb(0x1a1206);
/// The experience line of the last level.
pub const DONE: Rgba = Rgba::rgb(0xffe3a6);
pub const PLATE: Rgba = Rgba::rgb(0x06142f);
pub const PLATE_ALPHA: f32 = 0.80;
/// The empty part of a bar and the thin dark line round it.
pub const TRACK: Rgba = Rgba::rgb(0x6e88a0);
pub const EDGE: Rgba = Rgba::rgb(0x030817);
pub const SHADOW: Rgba = Rgba::rgb(0x020612);
/// Sideways per upwards.
pub const LEAN: f32 = 0.30;
/// From the window's edge to every group.
pub const MARGIN: f32 = 56.;
pub const GAP: f32 = 24.;
/// The most a line of text shrinks before it ends with an ellipsis.
const LEAST: f32 = 0.62;
/// Capitals and figures are this high (em) in all four faces.
const CAPS: f32 = 0.70;

pub const FIGURE: FontRole = FontRole::SemiBold;
pub const NAME: FontRole = FontRole::Condensed;

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0., 1.);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Rgba { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: 255 }
}

/// Text width at `px`.
pub fn width(text: &str, px: f32, role: FontRole) -> f32 {
    FontSet::get().width(role, px, text)
}

/// "V5" stays, a level that is only a number becomes "LV 50".
pub fn level_text(label: &str) -> String {
    let number = !label.is_empty() && label.bytes().all(|b| b.is_ascii_digit());
    if number { format!("LV {label}") } else { label.into() }
}

pub fn button_ink(kind: GlyphKind) -> Rgba {
    match kind {
        GlyphKind::Symbol(s) => theme::symbol_colour(s),
        GlyphKind::Letter('Y') => theme::SYMBOL_TRIANGLE,
        GlyphKind::Letter('A') => theme::SYMBOL_CROSS,
        GlyphKind::Letter('B') => theme::SYMBOL_CIRCLE,
        _ => theme::SYMBOL_SQUARE,
    }
}

/// One group's painter: `x`, `y` = its top left corner in design units, `u` = design units per pixel of the 1440 high picture, `a` = its
/// opacity. All arguments below are lengths of that picture from the corner.
pub struct Pen<'a> {
    pub out: &'a mut Vec<Prim>,
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub a: f32,
}

#[derive(Clone, Copy)]
pub struct Type {
    pub px: f32,
    pub role: FontRole,
    pub align: Align,
    pub ink: Rgba,
    pub a: f32,
    pub max: f32,
    pub shadow: bool,
}

impl Type {
    pub const fn new(px: f32, role: FontRole, ink: Rgba) -> Type {
        Type { px, role, align: Align::Left, ink, a: 1., max: 0., shadow: true }
    }
    pub const fn right(self) -> Type { Type { align: Align::Right, ..self } }
    pub const fn centre(self) -> Type { Type { align: Align::Center, ..self } }
    pub const fn max(self, max: f32) -> Type { Type { max, ..self } }
    pub const fn fade(self, a: f32) -> Type { Type { a, ..self } }
    /// On a plate or chip: no shadow.
    pub const fn flat(self) -> Type { Type { shadow: false, ..self } }
}

impl Pen<'_> {
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(self.x + x * self.u, self.y + y * self.u, w * self.u, h * self.u)
    }

    /// Text whose capitals / figures are centred on `y`. Returns its width.
    pub fn text(&mut self, s: &str, x: f32, y: f32, t: Type) -> f32 {
        let a = t.a * self.a;
        if s.is_empty() || a <= 0. { return 0. }
        let full = width(s, t.px, t.role);
        let k = if t.max > 0. && full > t.max { (t.max / full).max(LEAST) } else { 1. };
        let px = t.px * k;
        let sink = FontSet::get().centre_to_baseline(t.role) - CAPS * 0.5;
        let run = TextRun {
            x: self.x + x * self.u,
            y: self.y + (y - sink * px) * self.u,
            role: t.role,
            px: px * self.u,
            colour: t.ink.tint(a),
            align: t.align,
            max_w: if t.max > 0. { (t.max + 0.5) * self.u } else { 0. },
            track: 0.,
            text: s.into(),
        };
        if t.shadow {
            let under = TextRun { y: run.y + 2. * self.u, colour: SHADOW.tint(a), ..run.clone() };
            self.out.push(Prim::Shade { run: under, sigma: 3.2 * self.u });
        }
        self.out.push(Prim::Text(run));
        full * k
    }

    /// Leaning plate, its bottom edge from `x` to `x + w`.
    pub fn para(&mut self, x: f32, y: f32, w: f32, h: f32, ink: Rgba, a: f32) {
        if w <= 0. || a <= 0. { return }
        let rect = self.rect(x, y, w, h);
        self.out.push(Prim::Slant { rect, lean: LEAN, fill: ink.tint(a * self.a), border: None, blur: 0. });
    }

    fn glow(&mut self, x: f32, y: f32, w: f32, h: f32, ink: Rgba, a: f32, sigma: f32) {
        if a <= 0. { return }
        let rect = self.rect(x, y, w, h);
        self.out.push(Prim::Slant { rect, lean: LEAN, fill: ink.tint(a * self.a), border: None, blur: sigma * self.u });
    }

    fn track(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let rect = self.rect(x, y, w, h);
        let border = Some(Border { width: 1.5 * self.u, colour: EDGE.tint(0.5 * self.a) });
        self.out.push(Prim::Slant { rect, lean: LEAN, fill: TRACK.tint(0.55 * self.a), border, blur: 0. });
    }

    /// A bar of `n` leaning cells.
    pub fn cells(&mut self, x: f32, y: f32, w: f32, h: f32, share: f32, ink: Rgba, n: usize) {
        let cell = (w - (n - 1) as f32 * 5.) / n as f32;
        for i in 0..n {
            let at = x + i as f32 * (cell + 5.);
            let part = (share * n as f32 - i as f32).clamp(0., 1.);
            self.track(at, y, cell, h);
            if part > 0.02 { self.para(at, y, cell * part, h, ink, 1.); }
        }
    }

    /// The experience line. `flash` = the white moment of a new level.
    pub fn line(&mut self, x: f32, y: f32, w: f32, share: f32, last: bool, flash: f32) {
        self.track(x, y, w, 6.);
        if last { self.glow(x, y, w, 6., DONE, 0.9, 6.); }
        self.para(x, y, w * share.clamp(0., 1.), 6., if last { DONE } else { GOLD }, 1.);
        if flash > 0. {
            self.glow(x, y, w, 6., Rgba::rgb(0xffffff), flash, 9.);
            self.para(x, y, w, 6., Rgba::rgb(0xffffff), flash);
        }
    }

    /// The plate of prompts, notes and bars with its light foot line.
    pub fn plate(&mut self, w: f32, h: f32) {
        self.para(-h * LEAN * 0.5, 0., w, h, PLATE, PLATE_ALPHA);
        self.para(-h * LEAN * 0.5 - 1., h - 4., w, 4., CYAN, 1.);
    }

    /// Dark spot behind a group.
    pub fn soft(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let rect = self.rect(x, y, w, h);
        self.out.push(Prim::Soft { rect, fill: EDGE.tint(0.62 * self.a) });
    }

    pub fn picture(&mut self, id: u32, x: f32, y: f32, w: f32, h: f32, a: f32, shadow: bool) {
        let a = a * self.a;
        if a <= 0. { return }
        let rect = self.rect(x, y, w, h);
        if shadow {
            let under = Rect::new(rect.x, rect.y + 3. * self.u, rect.w, rect.h);
            self.out.push(Prim::PicShade { rect: under, id, sigma: 4. * self.u, colour: SHADOW.tint(0.8 * a) });
        }
        self.out.push(Prim::Image { rect, id, radius: 0., tint: Rgba::rgb(0xffffff).tint(a) });
    }

    /// A sign of `shapes` around (`x`, `y`), its box `side` wide.
    pub fn sign(&mut self, shape: Shape, x: f32, y: f32, side: f32, turn: f32, ink: Rgba, a: f32) {
        let rect = self.rect(x - side * 0.5, y - side * 0.5, side, side);
        self.out.push(Prim::Mark { rect, shape, turn, colour: ink.tint(a * self.a) });
    }

    pub fn bar(&mut self, x: f32, y: f32, w: f32, h: f32, ink: Rgba, a: f32) {
        let rect = self.rect(x, y, w, h);
        self.out.push(Prim::RRect { rect, radius: 0., fill: ink.tint(a * self.a), border: None });
    }

    pub fn ring(&mut self, x: f32, y: f32, r: f32, fill: Rgba, border: (f32, Rgba)) {
        let rect = self.rect(x - r, y - r, 2. * r, 2. * r);
        let border = Some(Border { width: border.0 * self.u, colour: border.1.tint(border.1.a as f32 / 255. * self.a) });
        self.out.push(Prim::RRect { rect, radius: r * self.u, fill: fill.tint(fill.a as f32 / 255. * self.a), border });
    }

    /// Width of a key cap or pad button `h` high.
    pub fn cap_width(binding: &Binding, h: f32) -> f32 {
        match binding {
            Binding::Pad(_) => h,
            Binding::Key(k) => h.max(width(k, h * 0.56, FIGURE) + h * 0.6),
        }
    }

    /// A key cap or pad button, left edge `x`, centre `y`. Returns its width.
    pub fn cap(&mut self, binding: &Binding, x: f32, y: f32, h: f32) -> f32 {
        let w = Self::cap_width(binding, h);
        match binding {
            Binding::Pad(kind) => {
                let rect = self.rect(x, y - h * 0.5, h, h);
                self.out.push(Prim::Glyph { rect, kind: *kind, colour: button_ink(*kind).tint(self.a) });
            }
            Binding::Key(k) => {
                let rect = self.rect(x, y - h * 0.5, w, h);
                let border = Some(Border { width: 2. * self.u, colour: Rgba::rgb(0xddebf5).tint(0.8 * self.a) });
                self.out.push(Prim::RRect { rect, radius: h * 0.2 * self.u, fill: Rgba::rgb(0x0b1222).tint(self.a), border });
                self.bar(x + 5., y + h * 0.5 - 6., w - 10., 2., Rgba::rgb(0xddebf5), 0.45);
                self.text(k, x + w * 0.5, y - 1., Type::new(h * 0.56, FIGURE, WHITE).centre().flat());
            }
        }
        w
    }
}

/// The plate over `r` given in design units (lines of text the kit lays out).
pub fn plate_kit(out: &mut Vec<Prim>, r: Rect, a: f32) {
    Pen { out, x: r.x, y: r.y, u: 0.5, a }.plate(r.w * 2., r.h * 2.);
}

/// What the player presses: a key's name or a pad button.
#[derive(Clone, Debug, PartialEq)]
pub enum Binding {
    Key(String),
    Pad(GlyphKind),
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_bare_number_is_a_level() {
        assert_eq!((level_text("V5"), level_text("50"), level_text("")), ("V5".into(), "LV 50".into(), String::new()));
    }
    #[test]
    fn capitals_sit_on_the_line_they_are_given() {
        let mut out = vec![];
        Pen { out: &mut out, x: 0., y: 0., u: 1., a: 1. }.text("88", 0., 100., Type::new(60., FIGURE, WHITE).flat());
        let Prim::Text(t) = &out[0] else { panic!() };
        let base = t.y + FontSet::get().centre_to_baseline(FIGURE) * t.px;
        assert!((base - 121.).abs() < 0.01, "{base}");
    }
}
