//! Native text for submitted strings with no dedicated page or panel.
//! Positions are in 1280x720 design space. Every run carries its own opacity.
use super::{
    orbit::paint::{GOLD, ICE, INK, WHITE},
    slant_style as style,
    prim::{Align, Border, FontRole, GlyphKind, Prim, Rect, TextRun},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Prompt,
    Banner,
    Message,
    Subtitle,
    Row,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    Text(String),
    Key(String),
    Pad(GlyphKind),
}

#[derive(Clone, Debug)]
pub struct Line {
    pub spans: Vec<Span>,
    pub place: Place,
    pub xy: [f32; 2],
    pub alpha: f32,
    pub height: f32,
}

impl Line {
    pub fn label(&self) -> String {
        self.spans
            .iter()
            .filter_map(|s| match s {
                Span::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Collapse the drop shadow/foreground pair at the same anchor only.
    pub fn push(self, lines: &mut Vec<Self>) {
        if self.alpha <= 0. || self.spans.is_empty() {
            return;
        }
        if let Some(old) = lines.iter_mut().rev().find(|p| {
            p.spans == self.spans && p.xy.iter().zip(self.xy).all(|(a, b)| (a - b).abs() <= 6.)
        }) {
            if self.alpha >= old.alpha {
                *old = self;
            }
        } else {
            lines.push(self);
        }
    }

    /// Width of a span at letter size `px`, in the face `paint` uses.
    fn advance(s: &Span, px: f32) -> f32 {
        use super::kit::text::TextMeasure;
        let of = |t: &str, px: f32| super::font::FontMeasure.width(FontRole::SemiBold, px, t);
        match s {
            Span::Text(t) => of(t, px),
            Span::Key(k) => (of(k, px * 0.8) + px).max(1.6 * px),
            Span::Pad(_) => 1.6 * px,
        }
    }

    /// Width of the whole line at letter size `px` (as `paint` draws it, before it makes a too long one smaller).
    pub fn width(&self, px: f32) -> f32 {
        self.spans.iter().map(|s| Self::advance(s, px)).sum()
    }

    pub fn paint(&self, out: &mut Vec<Prim>) {
        let a = self.alpha.clamp(0., 1.);
        let px = self.height.clamp(16., 32.);
        let width = |s: &Span| Self::advance(s, px);
        let total = self.width(px);
        let k = (1190. / total.max(1.)).min(1.);
        let w = total * k;
        let [left, top] = self.xy;
        let mut x = left.clamp(30., (1250. - w).max(30.));
        let y = (top + 0.56 * px).clamp(28., 692.);
        let accent = match self.place {
            Place::Banner | Place::Prompt => GOLD,
            _ => ICE,
        };
        if self.place != Place::Row {
            style::plate_kit(out, Rect::new(x - 16., y - px * 0.81, w + 32., px * 1.62), a);
        }
        for span in &self.spans {
            let advance = k * width(span);
            match span {
                Span::Pad(kind) => {
                    let d = px * k * 1.2;
                    out.push(Prim::Glyph {
                        rect: Rect::new(x + (advance - d) * 0.5, y - 0.5 * d, d, d),
                        kind: *kind,
                        colour: accent.tint(a),
                    });
                }
                Span::Key(t) | Span::Text(t) => {
                    let key = matches!(span, Span::Key(_));
                    if key {
                        out.push(Prim::RRect {
                            rect: Rect::new(x + 2. * k, y - 0.64 * px, advance - 4. * k, px * 1.28),
                            radius: 4.,
                            fill: INK.tint(a),
                            border: Some(Border {
                                width: 1.,
                                colour: accent.tint(a),
                            }),
                        });
                    }
                    out.push(Prim::Text(TextRun {
                        x: x + advance * 0.5,
                        y,
                        px: px * k * if key { 0.8 } else { 1. },
                        max_w: advance,
                        track: 0.,
                        text: t.clone(),
                        align: Align::Center,
                        role: FontRole::SemiBold,
                        colour: WHITE.tint(a),
                    }));
                }
            }
            x += advance;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_key_and_fade_are_native() {
        let mut lines = Vec::new();
        for alpha in [0., 0.15, 0.5] {
            Line {
                spans: vec![Span::Text("Press ".into()), Span::Key("E".into())],
                place: Place::Prompt,
                xy: [10., 25.],
                alpha,
                height: 22.,
            }
            .push(&mut lines);
        }
        assert_eq!(lines.len(), 1);
        let mut out = vec![];
        lines[0].paint(&mut out);
        assert!(
            out.iter()
                .any(|p| matches!(p,Prim::Text(t) if t.text=="E" && t.colour.a.abs_diff(128)<=1))
        );
    }
}
