//! Optional device-aware controls. The caller owns eligibility and localization.
use super::{Chart, Flight, Hit, Prim, Rect};
use super::super::paint::{ICE, INK, label};
use super::super::super::{kit::skin2 as k, prim::{Align, GlyphKind, Rgba}};

pub struct Controls<'a> {
    pub available: &'a [bool],
    pub glyphs: [GlyphKind; 3],
    pub back: &'a str,
    pub collectible: &'a str,
    pub icon: Option<u32>,
    pub locked: &'a str,
}

impl Controls<'_> {
    pub(super) fn enabled(&self, i: usize) -> bool {
        self.available.get(i).copied().unwrap_or(false)
    }
}

pub(super) fn lock(out: &mut Vec<Prim>, r: Rect, colour: Rgba) {
    let x = r.right() - 23.;
    let y = r.cy() - 8.;
    for (dx, dy, w, h) in [(2.,0.,8.,2.), (2.,1.,2.,6.), (8.,1.,2.,6.), (0.,6.,12.,10.)] {
        out.push(Prim::RRect { rect: Rect::new(x+dx, y+dy, w, h), radius: 1., fill: colour, border: None });
    }
}

pub(super) fn paint(f: &mut Flight, c: &Chart, keys: &Controls, out: &mut Vec<Prim>, x: f32, y: f32) {
    let here = c.here == Some(c.selected);
    for (i, (act, key, name)) in [
        (Hit::Secondary, "F", c.secondary),
        (Hit::Travel, "Enter", c.travel),
        (Hit::Cancel, "Esc", keys.back),
    ].into_iter().enumerate() {
        let r = if i == 2 { Rect::new(47., 627., 244., 42.) }
                else { Rect::new(x + 13., y + i as f32 * 47., 252., 42.) };
        if i == 1 && (here || !keys.enabled(c.selected)) {
            k::chamfer(out, r, 8., Rgba::rgb(0x14435c), INK, Some((1., ICE)), None);
            label(out, r.cx(), r.cy(), 223., 19., ICE, Align::Center, if here { c.local } else { keys.locked });
            continue;
        }
        f.hits.push((r, act, false));
        if c.keyboard {
            k::button(out, r, i == 1, key, name);
        } else {
            k::button(out, r, i == 1, "", "");
            out.push(Prim::Glyph {
                rect: Rect::new(r.x + 11., r.cy() - 13., 26., 26.),
                kind: keys.glyphs[i], colour: if i == 1 { INK } else { ICE },
            });
            label(out, r.x + 141., r.cy(), 187., 17., if i == 1 { INK } else { ICE },
                  Align::Center, &name.to_uppercase());
        }
    }
}

pub(super) fn amount(out: &mut Vec<Prim>, keys: &Controls, x: f32, y: f32, value: &str) {
    let mut left = x + 16.;
    if let Some(id) = keys.icon {
        out.push(Prim::Image { rect: Rect::new(left, y + 6., 23., 27.), id,
                               radius: 0., tint: Rgba::rgb(0xffffff) });
        left += 28.;
    }
    label(out, left, y + 19., x + 192. - left, 17., ICE, Align::Left, keys.collectible);
    label(out, x + 261., y + 19., 65., 19., ICE, Align::Right, value);
}
