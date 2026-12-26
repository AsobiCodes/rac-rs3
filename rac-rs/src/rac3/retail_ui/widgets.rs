//! Live reverse dictionary, scoped to this virtual entry. A page may allocate
//! or recycle widgets between two calls in the very same picture.
use super::{
    art::{self, ptr},
    instruments::{Batch, float, ink},
    rd,
};
use rac_engine::ui::instruments::{Gauge, Mark, Radar, Rail, RailKind};

pub(super) struct Page<'a> {
    ram: &'a [u8],
    paint: u32,
    data: &'a [u8],
}
impl<'a> Page<'a> {
    pub(super) fn bind(ram: &'a [u8], paint: u32) -> Option<Self> {
        // 07 5157a8. Read both halves at this overlay's verified dispatch.
        let site = paint.checked_sub(0x7298)?;
        let hi = rd(ram, site + 4)?;
        let lo = rd(ram, site + 24)?;
        if hi >> 16 != 0x3c02 || lo >> 16 != 0x2444 {
            return None;
        }
        let ui = (hi << 16).wrapping_add_signed(lo as i16 as i32);
        let stack = ptr(ram, ui.checked_add(4)?)?;
        let depth = rd(ram, stack + 20)?;
        if depth > 4 {
            return None;
        }
        let active = ptr(ram, stack + depth * 4)?;
        let base = ptr(ram, active)? as usize + 0x1cc;
        Some(Self {
            ram,
            paint,
            data: ram.get(base..base + 8192)?,
        })
    }
    pub(super) fn id(&self, node: u32) -> Option<u32> {
        let row = self
            .data
            .chunks_exact(8)
            .find(|e| e[4..] == node.to_le_bytes())?;
        rd(row, 0).filter(|v| *v != 0 && *v != u32::MAX)
    }
    pub(super) fn method(&self, node: u32) -> Option<u32> {
        rd(self.ram, ptr(self.ram, node + 8)? + 28)?.checked_sub(self.paint)
    }
    pub(super) fn visible(&self, node: u32) -> bool {
        rd(self.ram, node + 12).is_some_and(|v| v & 1 != 0)
    }
    pub(super) fn bounds(&self, v: u32) -> Option<[f32; 4]> {
        let r = self.ram;
        let b = [
            float(r, v + 16)?,
            float(r, v + 20)?,
            float(r, v + 24)?,
            float(r, v + 28)?,
        ];
        b.iter().all(|n| n.abs() <= 3.).then_some(b)
    }
    pub(super) fn opacity(&self, v: u32) -> Option<f32> {
        Some(if self.visible(v) {
            ink(rd(self.ram, v + 56)?).a as f32 / 255.
        } else {
            0.
        })
    }
    pub(super) fn symbol(&self, b: &mut Batch, v: u32, table: u32) -> Option<()> {
        let m = self.picture(b, v, table)?;
        b.hud.symbols.push(m);
        Some(())
    }
    fn picture(&self, b: &mut Batch, v: u32, table: u32) -> Option<Mark> {
        if self.method(v)? != 0x13c8 || !self.visible(v) {
            return None;
        }
        let key = rd(self.ram, v + 72)?;
        let ix = art::lookup(self.ram, table, key & 65535, key >> 16)?;
        let [x, y, w, h] = self.bounds(v)?;
        let (w, h) = (w.abs(), h.abs());
        let mut m = Mark {
            rect: match rd(self.ram, v + 12)? & 0x1e00 {
                0xa00 => [x, y, w, h],
                0x1e00 => [x - w / 2., y - h / 2., w, h],
                _ => return None,
            },
            ink: ink(rd(self.ram, v + 56)?),
            angle: 0.,
            image: None,
        };
        b.images.add(self.ram, table, ix, 0xd000 + ix, &mut m)?;
        Some(m)
    }
    // The movie HUD paints the bottom symbol as a sprite but the
    // adjacent count as a multi-line text node. They fade separately.
    fn counter(&self, c: &[(u32,u32)]) -> Option<(String, [f32; 2])> {
        let child = |id| c.iter().find(|(k,_)| *k == id).map(|p| p.1);
        let icon = child(0x73000d)?;
        let text = child(0x73000e)?;
        if self.method(icon)? != 0x13c8 || self.method(text)? != 0x28c0
            || !self.visible(text) || !self.visible(icon) { return None; }
        let data = ptr(self.ram, text + 44)?;
        let address = rd(self.ram, data + 16)? as usize;
        let src = self.ram.get(address..address + 5)?;
        let digits = &src[..src.iter().position(|v| *v == 0)?];
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) { return None; }
        let [x,y,_,_] = self.bounds(icon)?;
        Some((String::from_utf8(digits.to_vec()).ok()?, [x,y]))
    }
    fn radar(&self, b: &mut Batch, c: &[(u32, u32)], gp: u32) -> Option<()> {
        let mut opacity = [0.; 3];
        let mut centre = None;
        for (i, key) in [0x30, 0x2f, 0x31].into_iter().enumerate() {
            let v = c
                .iter()
                .find(|(_, v)| {
                    self.method(*v) == Some(0x3970) && rd(self.ram, *v + 64) == Some(key)
                })?
                .1;
            let [x, y, w, h] = self.bounds(v)?;
            if w <= 0. || h <= 0. {
                return None;
            }
            if let Some(old) = centre {
                if old != [x, y, w, h] {
                    return None;
                }
            }
            centre = Some([x, y, w, h]);
            opacity[i] = self.opacity(v)?;
        }
        let [x, y, w, h] = centre?;
        // Decode GP-relative loads from the caller shape. The centre and
        // surround scale belong to the three graphic widgets. The effective
        // range circle is independently scaled by the projection.
        let ra = super::bound::BIND
            .iter()
            .find(|row| row.1 == self.paint && row.3 != 0)?
            .3;
        let load = |delta: u32| {
            let op = rd(self.ram, ra - delta)?;
            if op >> 21 != 0x63c {
                return None;
            }
            float(self.ram, gp.wrapping_add_signed(op as i16 as i32))
        };
        let radius = load(0xd4)?;
        let ring = [radius * load(0x98)?, radius * load(0x90)?];
        if !ring.iter().all(|n| (0.01..=0.25).contains(n)) {
            return None;
        }
        b.hud.radar = Some(Radar {
            ring,
            centre: [x, y],
            radius: [0.102 * w / 1.75, 0.12 * h / 1.75],
            opacity,
        });
        Some(())
    }
    fn rail(&self, b: &mut Batch, c: &[(u32, u32)], ids: [u32; 3], kind: RailKind) -> Option<()> {
        let mut opacity = [0.; 3];
        let mut fill = 0;
        for (i, id) in ids.into_iter().enumerate() {
            let v = c
                .iter()
                .find(|(_, v)| {
                    self.method(*v) == Some(0x3970) && rd(self.ram, *v + 64) == Some(id)
                })?
                .1;
            opacity[i] = self.opacity(v)?;
            fill = v;
        }
        let [x, y, w, _] = self.bounds(fill)?;
        let fraction = 1. - float(self.ram, fill + 60)?;
        if !(0.0..=1.).contains(&fraction) || w == 0. {
            return None;
        }
        b.hud.rails.push(Rail {
            centre: [x, y],
            reverse: w < 0.,
            fraction,
            opacity,
            kind,
            portrait: None,
        });
        Some(())
    }
    fn comic(&self, b: &mut Batch, c: &[(u32, u32)], id: u32, table: u32) -> Option<()> {
        let node = |key| c.iter().find(|(k, _)| *k == key).map(|p| p.1);
        match id {
            0x10002a => {
                let v = node(0x10002d)?;
                let [x, y, span, _] = self.bounds(v)?;
                let mut pips = [None; 10];
                for (i, p) in pips.iter_mut().enumerate() {
                    let v = node(0x10002e + i as u32)?;
                    if self.visible(v) && rd(self.ram, v + 72)? & 65535 == 0xed8d {
                        *p = Some(self.opacity(v)?);
                    }
                }
                let cap = self.opacity(node(0x100038)?)?;
                // The ten nodes are the empty steps, as many as the hero can have. What is left of his health is the bar behind them,
                // 0.02 wide a step, in the game's own colour for it.
                b.hud.gauges.push(Gauge::Pips {
                    origin: [x, y],
                    lit: if self.visible(v) { span / 0.02 } else { 0. },
                    ink: ink(rd(self.ram, v + 56)?),
                    pips,
                    cap,
                });
                let _ = self.symbol(b, node(0x10002b)?, table);
            }
            0x100023 => {
                let _ = self.symbol(b, node(0x100025)?, table);
                for k in 0x100026..=0x100028 {
                    let v = node(k)?;
                    if !self.visible(v) {
                        continue;
                    }
                    let [x, y, w, h] = self.bounds(v)?;
                    let colour = ink(rd(self.ram, v + 56)?);
                    b.hud.gauges.push(Gauge::Charge {
                        end: [x, y],
                        size: [w, h],
                        ink: colour,
                    });
                }
            }
            0x100013 => {
                let _ = self.symbol(b, node(0x100015)?, table);
            }
            _ => return None,
        }
        Some(())
    }
}

pub(super) fn group(
    b: &mut Batch,
    r: &[u8],
    paint: u32,
    g: u32,
    table: u32,
    gp: u32,
) -> Option<u32> {
    if !(0x100000..0x1ffff00).contains(&g) {
        return None;
    }
    let page = Page::bind(r, paint)?;
    if page.method(g)? != 0 || !page.visible(g) {
        return None;
    }
    let id = page.id(g)?;
    let list = ptr(r, g + 44)?;
    let count = rd(r, list + 72)?;
    if rac_engine::draw_gate::diagnostic() {
        eprintln!(
            "ui-group field={} widget={g:x} id={id:x} children={count}",
            b.pic
        );
    }
    super::late::notes(b,r,&page,id,list,count,table);
    if count > 18
        || !matches!(
            id,
            0x30000
                | 0x550001
                | 0x550006
                | 0x55000b
                | 0x550010
                | 0x730000
                | 0x73000f
                | 0x100013
                | 0x100023
                | 0x10002a
        )
    {
        return Some(id);
    }
    let mut c = Vec::with_capacity(count as usize);
    for i in 0..count {
        let v = ptr(r, list + 4 * i)?;
        c.push((page.id(v)?, v));
    }
    match id {
        0x30000 => {
            page.radar(b, &c, gp)?;
        }
        0x730000 => {
            b.counter = page.counter(&c);
            for (lo, hi) in [(0x730001, 0x730004), (0x730006, 0x730009)] {
                let part: Vec<_> = c
                    .iter()
                    .copied()
                    .filter(|(k, _)| *k >= lo && *k <= hi)
                    .collect();
                let _ = page.rail(b, &part, [0x71, 0x70, 0x72], RailKind::Duel);
            }
            for &(k, v) in &c {
                if matches!(k, 0x730004 | 0x730009) {
                    let face = page.picture(b, v, table);
                    let at = b.hud.rails.len().checked_sub(if k == 0x730004 { 2 } else { 1 });
                    if let Some(rail) = at.and_then(|i| b.hud.rails.get_mut(i)) { rail.portrait = face; }
                } else if k == 0x73000d {
                    let picture = page.picture(b, v, table);
                    match &b.counter {
                        Some((count, _)) => b.hud.tally = Some((count.clone(), picture)),
                        None => b.hud.symbols.extend(picture),
                    }
                }
            }
        }
        0x73000f => {
            page.rail(b, &c, [0x74, 0x73, 0x75], RailKind::Small)?;
        }
        0x100013 | 0x100023 | 0x10002a => {
            page.comic(b, &c, id, table)?;
        }
        _ => {
            if c.len() != 4
                || c.iter()
                    .enumerate()
                    .any(|(i, (key, _))| *key != id + 1 + i as u32)
            {
                return None;
            }
            page.rail(b, &c, [0x71, 0x70, 0x72], RailKind::Boss)?;
            if rd(r, c[3].1 + 72)? & 65535 == 0xed59 {
                let face = page.picture(b, c[3].1, table);
                if let Some(rail) = b.hud.rails.last_mut() { rail.portrait = face; }
            }
        }
    }
    Some(id)
}
