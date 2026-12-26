//! The pause map's own projected coordinates are in sixteenths of a pixel.
//! There is no dependency on a retail overlay, a backbuffer or a previous view.
use super::{
    art,
    instruments::{self, Batch, ink, size},
    rd,
};
use ee_oracle::cpu::Cpu;
use rac_engine::ui::{
    instruments::{self as paint, Mark},
    kit::area_map::Hole,
    prim::{Prim, Rgba},
};

const TERRAIN: u32 = 0xb842;
#[derive(Default)]
pub(super) struct Area {
    pub terrain: Option<Mark>,
    marks: Vec<Mark>,
    selected: Option<u32>,
    labels: Vec<([f32; 4], String)>,
}
fn image(rect: [f32; 4], ink: Rgba, angle: f32) -> Option<Mark> {
    if !angle.is_finite()
        || !rect.iter().all(|n| n.is_finite() && n.abs() < 128.)
        || rect[2] <= 0.
        || rect[3] <= 0.
    {
        return None;
    }
    Some(Mark {
        rect,
        ink,
        angle,
        image: None,
    })
}
fn terrain(c: &Cpu, b: &mut Batch, table: u32, w: f32, h: f32) -> Option<()> {
    let r = &c.mem.ram;
    let m = c.g(16) as u32;
    let sp = c.g(29) as u32;
    if !(0x100000..0x400000).contains(&m) || !(0x100000..0x1ffff00).contains(&sp) {
        return None;
    }
    let selected = rd(r, m + 0x414)?;
    if c.g(4) as u32 != 0xe999
        || selected != c.g(5) as u32
        || selected != rd(r, m + 0x410)?
        || rd(r, m + 0x24)? != 1
        || rd(r, m + 0x42c)? == 0
    {
        return None;
    }
    let at = |i: u32| Some(rd(r, sp + i)? as i32 as f32 / 16.);
    let (x, y, right, bottom) = (at(0x70)?, at(0x74)?, at(0x78)?, at(0x7c)?);
    let mut mkr = image(
        [x / w, y / h, (right - x) / w, (bottom - y) / h],
        Rgba::rgb(0xffffff),
        0.,
    )?;
    b.images.terrain(r, table, selected, m, TERRAIN)?;
    mkr.image = Some(TERRAIN);
    b.map = Area {
        terrain: Some(mkr),
        selected: Some(selected),
        marks: Vec::new(),
        labels: Vec::new(),
    };
    if rac_engine::draw_gate::diagnostic() {
        eprintln!(
            "ui-map field={} selected={selected} bounds={x},{y},{right},{bottom}",
            b.pic
        );
    }
    Some(())
}
pub(super) fn capture(c: &Cpu, b: &mut Batch, kind: &str, table: u32) -> Option<()> {
    let r = &c.mem.ram;
    let [w, h] = size(r)?;
    let arg = |i| c.g(i) as u32;
    let f = |i: usize| f32::from_bits(c.f[i]);
    if kind == "heading" {
        // 26 328590 - e99a/3 uses ordinary pixels, unlike the map.
        let mut m = image(
            [f(12) / w, f(13) / h, f(14) / w, f(15) / h],
            ink(rd(r, arg(5))?),
            f(16),
        )?;
        let ix = arg(4);
        if ix != art::lookup(r, table, 0xe99a, 3)? {
            return None;
        }
        m.image = None; // the HUD draws its own arrow
        b.hud.heading = Some(m);
        return Some(());
    }
    if kind == "terrain" {
        return terrain(c, b, table, w, h);
    }
    b.map.terrain?;
    if kind == "caption" {
        // 430318, after 4319c0 localized and substituted the caption.
        let p = arg(4);
        if !(0x100000..0x1ffffe0).contains(&p) {
            return None;
        }
        let at = |n: u32| Some(rd(r, p + n)? as i16 as f32);
        let (x, y, right, bottom) = (at(4)?, at(0)?, at(6)?, at(2)?);
        if right <= x || bottom <= y {
            return None;
        }
        let text = arg(6) as usize;
        let buf = r.get(text..text + 80)?;
        let bytes = &buf[..buf.iter().position(|v| *v == 0)?];
        let mut label = String::new();
        for row in bytes.split(|v| *v == 1) {
            if !label.is_empty() {
                label.push(' ')
            }
            for span in super::text::decode(row) {
                if let rac_engine::ui::retail_text::Span::Text(t) = span {
                    label.push_str(&t)
                }
            }
        }
        if !label.is_empty() {
            b.map
                .labels
                .push(([x / w, y / h, (right - x) / w, (bottom - y) / h], label));
        }
        return Some(());
    }
    let (ix, mut mark) = match kind {
        "player" | "mission" => {
            let player = kind == "player";
            let ix = if player {
                let v = art::lookup(r, table, 0xe99a, 3)?;
                if v != arg(18) {
                    return None;
                }
                v
            } else {
                art::lookup(r, table, arg(17), arg(19))?
            };
            let colour = if player {
                ink(rd(r, arg(8))?)
            } else {
                Rgba::rgb(0xffffff)
            };
            let (x, y, dx, dy) = (f(12) / 16., f(13) / 16., f(14) / 16., f(15) / 16.);
            (
                ix,
                image(
                    [(x - dx) / w, (y - dy) / h, dx * 2. / w, dy * 2. / h],
                    colour,
                    f(16),
                )?,
            )
        }
        "icon-alt" => {
            // All six JALs belong to the map. Retain the shadow and foreground
            // independently, including the animated marker's own opacity.
            let [x, y, a, d] = [5, 6, 7, 8].map(|i| arg(i) as i32 as f32 / 16.);
            let colour = ink((arg(10) & 0xffffff) | ((arg(9) & 255) << 24));
            (arg(4), image([x / w, y / h, a / w, d / h], colour, 0.)?)
        }
        "tile" => {
            // 42fafc: one of eight transient highlights of a 16 by 16 cell.
            let [x, y, right, bottom] = [4, 5, 6, 7].map(|i| arg(i) as i32 as f32 / 16.);
            b.map.marks.push(image(
                [x / w, y / h, (right - x) / w, (bottom - y) / h],
                ink(arg(8)),
                0.,
            )?);
            return Some(());
        }
        _ => return None,
    };
    if b.map.marks.len() >= 1024 {
        return None;
    }
    let id = if mark.angle == 0. {
        0xe000 + ix.min(4095)
    } else {
        0xf000 + b.map.marks.len() as u32
    };
    b.images.add(r, table, ix, id, &mut mark)?;
    b.map.marks.push(mark);
    Some(())
}
pub(crate) fn draw(pic: u64, selected: u32, out: &mut Vec<Prim>, hole: &Hole) -> bool {
    instruments::with(pic, |b| {
        let Some(t) = b.map.terrain else { return false };
        if b.map.selected != Some(selected) || !b.images.ready(TERRAIN) {
            return false;
        }
        b.images.publish();
        paint::area(out, hole.rect, hole.src, t, &b.map.marks, &b.map.labels);
        true
    })
    .unwrap_or(false)
}
