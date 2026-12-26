//! Every pop-up of the game in one size and look (the slanted HUD's): hints and radio, prompts, notices, awards, save notes, unlocks.
//! `TEXT` is the one size, in pixels of a 1440 high picture like all of `slant_style.rs`; the player's HUD size scales it.
//! A pop-up takes whole texts, wraps them itself by the real font and is only as wide as they need.
use super::hud_slant::{side, Field};
use super::prim::{Prim, Rect, Rgba};
use super::retail_text::Span;
use super::slant_style::{self as style, Binding, Pen, Type, CYAN, FIGURE, GAP, GOLD, MARGIN, NAME, PLATE, PLATE_ALPHA, WHITE};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Letter size of a pop-up (22 px at 1080 lines).
pub const TEXT: f32 = 30.;
/// Its heading, condensed.
pub const HEAD: f32 = 26.;
/// A key cap or pad button in a line.
pub const CAP: f32 = 36.;
/// From one line to the next.
pub const PITCH: f32 = 40.;
/// Plate of one line, and how much of it stands beside the text.
pub const LINE: f32 = 56.;
pub const PAD: f32 = 30.;
/// The widest text (a little under a third of a 16:9 picture) and the most lines before it gets wider.
const WIDE: f32 = 750.;
const LINES: usize = 4;
/// The two groups at the bottom are this wide, and this high with the two quick slots.
const GROUP: [f32; 2] = [320., 242.];
const FACE: f32 = 104.;

static CORNERS: AtomicBool = AtomicBool::new(true);
static SIZE: AtomicU32 = AtomicU32::new(100);

/// The HUD's place and size as the player set them (percent). Below 90 % the words could not be read.
pub fn configure(corners: bool, scale: f32) {
    CORNERS.store(corners, Ordering::Relaxed);
    SIZE.store((scale * 100.).clamp(90., 150.) as u32, Ordering::Relaxed);
}

/// Window pixels per pixel of the 1440 high picture.
pub fn unit(h: f32) -> f32 {
    h / 1440. * SIZE.load(Ordering::Relaxed) as f32 / 100.
}

pub type Row = Vec<Span>;

/// Where a pop-up stands (design units); it is always centred.
#[derive(Clone, Copy)]
pub enum At {
    /// At the bottom between health and weapon, above them in a narrow window.
    Foot,
    /// Its lower edge.
    Above(f32),
    /// Its upper edge.
    Below(f32),
}

#[derive(Default)]
pub struct Popup {
    /// Paragraphs; each starts a new line.
    pub rows: Vec<Row>,
    /// Who speaks.
    pub face: Option<u32>,
    /// Keeps the picture's place free without a picture.
    pub sign: bool,
    /// The first paragraph is a heading.
    pub heading: bool,
    pub alpha: f32,
}

/// One word with what touches it ("[E]." is not torn apart).
struct Word {
    spans: Vec<Span>,
    w: f32,
}

fn binding(s: &Span) -> Option<Binding> {
    match s {
        Span::Key(k) => Some(Binding::Key(k.clone())),
        Span::Pad(k) => Some(Binding::Pad(*k)),
        Span::Text(_) => None,
    }
}

fn width(s: &Span) -> f32 {
    match s {
        Span::Text(t) => style::width(t, TEXT, FIGURE),
        _ => binding(s).map_or(0., |b| Pen::cap_width(&b, CAP) + 6.),
    }
}

fn words(row: &[Span]) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut open = false;
    let mut add = |s: Span, open: &mut bool| {
        let w = width(&s);
        match out.last_mut().filter(|_| *open) {
            Some(word) => { word.w += w; word.spans.push(s); }
            None => out.push(Word { spans: vec![s], w }),
        }
        *open = true;
    };
    for s in row {
        let Span::Text(t) = s else { add(s.clone(), &mut open); continue };
        for piece in t.split_inclusive(char::is_whitespace) {
            let word = piece.trim_end();
            if !word.is_empty() { add(Span::Text(word.into()), &mut open); }
            if word.len() != piece.len() { open = false; }
        }
    }
    out
}

/// The ends of the lines of `words` within `limit`.
fn breaks(words: &[Word], space: f32, limit: f32) -> Vec<usize> {
    let (mut ends, mut x) = (Vec::new(), 0.);
    for (i, w) in words.iter().enumerate() {
        if x > 0. && x + space + w.w > limit {
            ends.push(i);
            x = 0.;
        }
        x += if x > 0. { space } else { 0. } + w.w;
    }
    if !words.is_empty() { ends.push(words.len()); }
    ends
}

/// Lines of the paragraphs, each with its width: no more lines than `limit` asks for, and those as even as they go.
fn wrap(rows: &[Row], room: f32) -> Vec<(Row, f32, usize)> {
    let space = style::width("n n", TEXT, FIGURE) - 2. * style::width("n", TEXT, FIGURE);
    let list: Vec<Vec<Word>> = rows.iter().map(|r| words(r)).filter(|w| !w.is_empty()).collect();
    let count = |limit: f32| list.iter().map(|w| breaks(w, space, limit).len()).sum::<usize>();
    let mut limit = WIDE.min(room);
    while count(limit) > LINES && limit < room.min(WIDE * 1.4) { limit += 30.; }
    let most = count(limit);
    let (mut low, mut high) = (limit * 0.4, limit);
    for _ in 0..8 {
        let mid = (low + high) * 0.5;
        if count(mid) > most { low = mid } else { high = mid }
    }
    let mut out = Vec::new();
    for (n, w) in list.iter().enumerate() {
        let mut from = 0;
        for end in breaks(w, space, high) {
            let mut line: Row = Vec::new();
            for (i, word) in w[from..end].iter().enumerate() {
                if i > 0 { push(&mut line, Span::Text(" ".into())); }
                for s in &word.spans { push(&mut line, s.clone()); }
            }
            let wide = line.iter().map(width).sum();
            out.push((line, wide, n));
            from = end;
        }
    }
    out
}

/// Text joins the text before it: one run is spaced by the font.
fn push(line: &mut Row, s: Span) {
    if let (Some(Span::Text(a)), Span::Text(b)) = (line.last_mut(), &s) { a.push_str(b); return }
    line.push(s);
}

/// Paints the pop-up. Returns its box and the free place for a sign, both in design units; nothing without text.
pub fn paint(out: &mut Vec<Prim>, p: &Popup, w: u32, h: u32, at: At) -> Option<(Rect, Rect)> {
    let size = SIZE.load(Ordering::Relaxed) as f32 / 100.;
    let f = Field::new(CORNERS.load(Ordering::Relaxed), size, w, h, 0.);
    let face = if p.face.is_some() || p.sign { FACE + 22. } else { 0. };
    let room = (f.width() - 2. * (MARGIN + PAD) - face).max(200.);
    let lines = wrap(&p.rows, room);
    if lines.is_empty() || p.alpha <= 0. { return None }
    let widest = lines.iter().map(|l| l.1).fold(0., f32::max);
    // One word longer than the window: smaller.
    let k = (room / widest).min(1.);
    let mut high = LINE + PITCH * (lines.len() - 1) as f32;
    if face > 0. { high = high.max(FACE + 24.); }
    let wide = widest * k + face + 2. * PAD + side(high);
    let y = match at {
        At::Foot => {
            let clear = f.width() - 2. * (MARGIN + GROUP[0] + GAP);
            f.height() - MARGIN - high - if wide + side(high) > clear { GROUP[1] + GAP } else { 0. }
        }
        At::Above(v) => (v - f.top) / f.u - high,
        At::Below(v) => (v - f.top) / f.u,
    }.clamp(MARGIN, (f.height() - high - 20.).max(MARGIN));
    let mut pen = f.pen(out, (f.width() - wide) * 0.5, y, p.alpha.min(1.));
    let rect = Rect::new(pen.x, pen.y, wide * f.u, high * f.u);
    pen.plate(wide, high);
    let left = PAD + side(high) * 0.5;
    let picture = Rect::new(pen.x + left * f.u, pen.y + (high - 4. - FACE) * 0.5 * f.u, FACE * f.u, FACE * f.u);
    if let Some(id) = p.face {
        pen.bar(left - 2., (high - 4. - FACE) * 0.5 - 2., FACE + 4., FACE + 4., CYAN, 0.55);
        pen.picture(id, left, (high - 4. - FACE) * 0.5, FACE, FACE, 1., false);
    }
    let first = (high - 4.) * 0.5 - PITCH * (lines.len() - 1) as f32 * 0.5;
    let middle = (wide + face) * 0.5;
    for (i, (line, len, part)) in lines.iter().enumerate() {
        let y = first + PITCH * i as f32;
        // Beside a picture the lines start together.
        let mut x = if face > 0. { left + face } else { middle - len * k * 0.5 };
        for s in line {
            match binding(s) {
                Some(b) => { pen.cap(&b, x + 3., y, CAP * k); }
                None => if let Span::Text(t) = s { pen.text(t, x, y, Type::new(TEXT * k, FIGURE, if p.heading && *part == 0 { GOLD } else { WHITE }).flat()); }
            }
            x += width(s) * k;
        }
    }
    Some((rect, picture))
}

/// An unlock at the top right: plate as quads (the badge's own pass lies between plate and words), words for the UI. `slide` 0..1.
/// Returns [x, y, side] of the badge in window pixels.
pub fn unlock(quads: &mut Vec<crate::overlay::Quad>, out: &mut Vec<Prim>, w: f32, h: f32, head: &str, name: &str, ink: Rgba, a: f32, slide: f32) -> [f32; 3] {
    const HIGH: f32 = 92.;
    const BADGE: f32 = 68.;
    let sc = super::kit::Scale::fit(w as u32, h as u32);
    let u = unit(h);
    let len = style::width(name, TEXT, FIGURE).max(style::width(head, HEAD, NAME)).min(w / u - 2. * MARGIN - BADGE - 80.);
    let wide = PAD + BADGE + 18. + len + PAD + side(HIGH) * 2.;
    let x = w - (MARGIN + wide) * u + (1. - slide) * 60. * u;
    let under = crate::viewer::profile::meter_bottom(h);
    let y = if under > 0. { under + 8. * u } else { MARGIN * u };
    let lean = HIGH * style::LEAN * u;
    let mut plate = |from: f32, high: f32, ink: Rgba, a: f32| {
        let shift = |v: f32| (HIGH - v) / HIGH * lean;
        let mut q = Vec::new();
        crate::overlay::rect(&mut q, [x, y + from * u, wide * u, high * u], { let mut c = ink.to_f32(); c[3] = a; c });
        for mut q in q {
            let (t, b, r) = (shift(from), shift(from + high), wide * u - lean);
            q.corners = Some([[x + t, y + from * u], [x + t + r, y + from * u], [x + b + r, y + (from + high) * u], [x + b, y + (from + high) * u]]);
            quads.push(q);
        }
    };
    plate(0., HIGH, PLATE, PLATE_ALPHA * a);
    plate(HIGH - 4., 4., ink, a);
    let (dx, dy) = sc.to_design(x, y);
    let mut pen = Pen { out, x: dx, y: dy, u: u / sc.s, a };
    let at = PAD + side(HIGH) + BADGE + 18.;
    pen.text(head, at, 27., Type::new(HEAD, NAME, ink).max(len).flat());
    pen.text(name, at, 61., Type::new(TEXT, FIGURE, WHITE).max(len).flat());
    [x + (PAD + side(HIGH)) * u, y + (HIGH - 4. - BADGE) * 0.5 * u, BADGE * u]
}

/// The heading's look (notes that are painted elsewhere).
pub const fn heading() -> Type { Type::new(HEAD, NAME, GOLD) }
pub const fn body() -> Type { Type::new(TEXT, FIGURE, WHITE) }

#[cfg(test)]
mod tests {
    use super::*;
    fn hint() -> Popup {
        let t = |s: &str| Span::Text(s.into());
        let row = vec![t("Your controller can be configured with multiple button maps, including a map that places the fire command on "), Span::Key("R1".into()),
            t(".  To change to a different button map, press the START button then enter the Options Menu and select Controls.")];
        Popup { rows: vec![row], alpha: 1., ..Popup::default() }
    }
    #[test]
    fn a_hint_is_one_narrow_box_with_every_word() {
        for (w, h) in [(2560, 1440), (3440, 1440), (1920, 1440)] {
            let mut out = vec![];
            let (r, _) = paint(&mut out, &hint(), w, h, At::Foot).unwrap();
            let k = super::super::kit::Scale::fit(w, h).s;
            assert!(r.w * k <= 0.34 * 2560., "{} of {w}", r.w * k);
            let lines = wrap(&hint().rows, 2000.);
            assert!((2..=4).contains(&lines.len()));
            let all: String = lines.iter().flat_map(|l| l.0.iter()).filter_map(|s| match s { Span::Text(t) => Some(t.split_whitespace().collect::<String>()), _ => None }).collect();
            assert!(all.contains("Tochangetoadifferent") && all.contains("buttonthenenter"));
        }
    }
    #[test]
    fn a_stop_stays_with_its_key() {
        assert_eq!(words(&[Span::Text("on ".into()), Span::Key("E".into()), Span::Text(". To".into())]).len(), 3);
    }
}
