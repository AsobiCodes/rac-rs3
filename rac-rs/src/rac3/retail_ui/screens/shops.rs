//! Content of the current PAL tree, before it dispatches the child labels.
use super::{Cpu, Face, Sheet, Span, body, caption, label, raw, rd, text};
use crate::{orbit_c11::widget, pause_root::draw};

struct Tree<'a> {
    c: &'a Cpu,
    ctx: u32,
}

impl<'a> Tree<'a> {
    fn visible(&self, id: u32) -> Option<u32> {
        let r = &self.c.mem.ram;
        let node = widget(r, self.ctx, id)?;
        (rd(r, node + 12)? & 1 != 0).then_some(node)
    }

    fn flat(&self, id: u32) -> Option<&'a [u8]> {
        let p = rd(&self.c.mem.ram, self.visible(id)? + 60)?;
        raw(self.c, p).filter(|b| !b.is_empty())
    }

    fn layout(&self, id: u32) -> Option<&'a [u8]> {
        let r = &self.c.mem.ram;
        let obj = rd(r, self.visible(id)? + 0x2c)?;
        if !(0x100000..0x1ffff80).contains(&obj) {
            return None;
        }
        raw(self.c, rd(r, obj + 16)?).filter(|b| !b.is_empty())
    }

    fn localized(&self, id: u32) -> Option<&'a [u8]> {
        let r = &self.c.mem.ram;
        let (b, n) = draw::active_bank(r)?;
        let bank = r.get(b as usize..(b + 16 * n) as usize)?;
        let row = bank.chunks_exact(16).find(|row| rd(row, 4) == Some(id))?;
        raw(self.c, rd(row, 0)?)
    }

    // L1 4c1ce0 records the message and response mask. 4c1838 publishes
    // 33 and 34 independently. Lack of a live button is a progress notice.
    fn terminal(&self, base: u32) -> Option<Sheet> {
        let r = &self.c.mem.ram;
        let mut s = Sheet {
            face: Face::Terminal,
            ..Sheet::default()
        };
        if let Some(message) = self.layout(0x480033) {
            body(&mut s, message);
            if let Some(hint) = self.flat(0x480034) {
                caption(&mut s, hint);
            }
            return Some(s);
        }
        let count = rd(r, base + 0x740)?;
        let index = rd(r, base + 0x80)?;
        if count > 66 || index >= count || *r.get((base + 0x153 + 20 * index) as usize)? != 1 {
            return None;
        }
        let title = if rd(r, base + 0x744)? == 0 { 0x1807 } else { 0x1808 };
        s.heading = label(&text::decode(self.localized(title)?));
        body(&mut s, self.layout(0x480026)?);
        if let Some(hint) = self.flat(0x48002b) {
            caption(&mut s, hint);
        }
        Some(s)
    }

    // L3 4b1f28..4b21a0 uses 36-byte rows, unlike the weapon vendor.
    // 4b21f0 rebinds the two answers and hides 16 when browsing.
    fn ship(&self, base: u32) -> Option<Sheet> {
        let r = &self.c.mem.ram;
        let index = rd(r, base + 0x80)?;
        if index >= 0x600 / 36 {
            return None;
        }
        let row = base + 36 * index;
        let mut s = Sheet {
            face: Face::Shop,
            ..Sheet::default()
        };
        if let Some(name) = raw(self.c, rd(r, row + 0x154)?) {
            s.heading = label(&text::decode(name));
        }
        if s.heading.is_empty() {
            return None;
        }
        let cost = rd(r, row + 0x144)?;
        let balance = rd(r, crate::modern2_vendor::BOLTS)?;
        let price = label(&text::decode(self.localized(0x8f5)?));
        let unit = label(&text::decode(self.localized(0x282)?));
        s.rows.push(vec![Span::Text(format!(
            "{price} {cost}    /    {balance} {unit}"
        ))]);
        // 0c/0d/0f/17 are graphics in this bank, not flat labels.
        if let Some(t) = self.flat(0x480016) {
            body(&mut s, t);
        }
        for id in [0x480014, 0x480015] {
            if let Some(t) = self.flat(id) {
                caption(&mut s, t);
            }
        }
        (!s.actions.is_empty()).then_some(s)
    }

    // Phoenix comic selector. 3a4124..40 highlights the two selected
    // widgets, 3a4258..70 and 3a42b0..c8 restore their inactive colour.
    fn editor(&self) -> Option<Sheet> {
        let r = &self.c.mem.ram;
        let title = self.flat(0xb000e)?;
        if title != self.localized(0x18c2)? {
            return None;
        }
        let placeholder = self.localized(0x177b)?;
        let mut cells = Vec::new();
        let mut cursor = None;
        for i in 0..8 {
            let id = 0xb0017 + i;
            if self.flat(0xb000f + i)? != placeholder {
                return None;
            }
            let v = self.flat(id)?;
            if v.len() != 1 || !(v[0].is_ascii_graphic() || v[0] == b' ') {
                return None;
            }
            if rd(r, self.visible(id)? + 0x50)? & 0xffffff == 0xffffff {
                if cursor.replace(i as usize).is_some() {
                    return None;
                }
            }
            cells.push(label(&text::decode(if v == b" " { placeholder } else { v })));
        }
        let mut s = Sheet {
            heading: label(&text::decode(title)),
            face: Face::Slots {
                cells,
                cursor: cursor?,
            },
            ..Sheet::default()
        };
        // Input bits at 3a4238, 3a4294, 3a42f4, 3a42fc and 3a4384.
        for bit in [0x8000, 0x2000, 0x1000, 0x4000] {
            let hint = if crate::kbm_prompts::keyboard() {
                vec![Span::Key(crate::kbm_prompts::live_name(bit))]
            } else {
                // A direction glyph is drawn by the engine without relying on font coverage.
                Vec::new()
            };
            s.actions.push((bit, hint));
        }
        caption(&mut s, self.localized(0x8cb)?);
        Some(s)
    }
}

pub(super) fn read(c: &Cpu) -> Option<Sheet> {
    let slot = c.g(16) as u32;
    if !matches!(slot, 0 | 27) {
        return None;
    }
    let ctx = c.g(5) as u32;
    let r = &c.mem.ram;
    if !(0x100000..0x1ffd000).contains(&ctx) || rd(r, ctx + 0x50 + 4 * slot)? != c.g(4) as u32 {
        return None;
    }
    let tree = Tree { c, ctx };
    if slot == 0 {
        if c.pc != 0x50afd8 || rd(r, 0x1d545c)? != 3 {
            return None;
        }
        return tree.editor();
    }
    let base = draw::screen_vendor(r, ctx)?;
    if rd(r, base + 8)? != 1 || rd(r, base)? > 2 {
        return None;
    }
    match rd(r, base + 0x50)? {
        0 => tree.terminal(base),
        2 => tree.ship(base),
        _ => None,
    }
}

// L1 484e90 -> 484ebc binds the localized MODS caption within Weapons.
// The child may be hidden. Never infer a separate menu from the string ID.
pub(crate) fn mods_label(ram: &[u8], root: u32) -> Option<String> {
    use crate::menu_sites::{from_selector, origin, text_bank, widgets};
    let ui = from_selector(ram, origin(ram, root, 0x15b68) + 0x15b68)?;
    let [node] = widgets::<1>(ram, ui, 0xe0005)?;
    if !(0x100000..0x1ffff80).contains(&node) || rd(ram, node + 12)? & 1 == 0 {
        return None;
    }
    let ptr = rd(ram, node + 60)?;
    let (b, n) = text_bank(ram, root)?;
    let table = ram.get(b as usize..(b + 16 * n) as usize)?;
    if !table
        .chunks_exact(16)
        .any(|e| rd(e, 4) == Some(0xbf4) && rd(e, 0) == Some(ptr))
    {
        return None;
    }
    let bytes = ram.get(ptr as usize..)?;
    let end = bytes.iter().take(128).position(|v| *v == 0)?;
    Some(label(&text::decode(&bytes[..end])))
}
