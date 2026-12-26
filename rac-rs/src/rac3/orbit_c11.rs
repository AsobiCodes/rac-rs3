//! C11. Capture at the PAL paint hand, never from a previous menu view.
pub(crate) mod edges;
mod terminal;
pub(crate) mod museum;
pub(crate) use terminal::{retail_pad, popup_active, vendor};

use crate::{menu_sites, nm1_slots, nm3_hand, orbit_notices, pause_root::rd};
use ee_oracle::cpu::Cpu;
use rac_engine::{
    ui::{
        orbit::interrupt::{self, Panel},
    },
    viewer::Gpu,
};
use std::sync::Mutex;

const N: usize = 64;
struct Picture {
    number: u64,
    source: (u32, u32),
    panel: Panel,
}
static PICTURES: Mutex<[Option<Picture>; N]> = Mutex::new([const { None }; N]);

pub(crate) fn begin(field: u64) {
    if !crate::pause_root::draw::configured() {
        return;
    }
    edges::clear(field);
    let mut ring = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    if rac_engine::serve::first(field) == 0 {
        ring.fill_with(|| None);
    }
    ring[field.wrapping_add(1) as usize % N] = None;
}

fn publish(c: &Cpu, field: u64, panel: Panel) -> Option<u64> {
    let number = field.checked_add(1)?;
    let mut ring = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    let slot = &mut ring[number as usize % N];
    // A validated second paint by this same leaf supersedes its earlier
    // contents. Do not mix a stale overlay with the newer retail text.
    let source = (c.pc, c.g(31) as u32);
    if slot.as_ref().is_some_and(|p| p.number != number || p.source != source) {
        return None;
    }
    *slot = Some(Picture { number, source, panel });
    Some(field)
}

pub(crate) fn draw(g: &mut Gpu, number: u64, movie: bool) {
    if movie || !crate::pause_root::draw::enabled() || crate::omni_pc::modal() {
        return;
    }
    let panel = {
        let ring = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        ring[number as usize % N]
            .as_ref()
            .filter(|p| p.number == number)
            .map(|p| p.panel.clone())
    };
    let mut overlay = Vec::new();
    if let Some(panel) = panel {
        if panel.body.is_empty() && panel.hint.is_none() { return; }
        let cross = crate::kbm_prompts::physical_symbol(rac_engine::ui::prim::Symbol::Cross);
        interrupt::append(&mut overlay, &panel, number, crate::host_screens::look().glyphs.glyph(cross));
    } else if !edges::append(&mut overlay, number) {
        return;
    }
    let mut out = g.ui_gpu.scene().map(|s| s.to_vec()).unwrap_or_default();
    out.append(&mut overlay);
    g.ui_gpu.set_scene(out);
}

// PAL 03 5030f0. +1c8 counts entries, it is not the last bucket.
// Probe all collisions. A null value ends the chain, a deleted copy
// must never supply a widget from another screen.
pub(crate) fn widget(ram: &[u8], ctx: u32, id: u32) -> Option<u32> {
    if !(0x100000..0x1ffd000).contains(&ctx) || !(1..=1024).contains(&rd(ram, ctx + 0x1c8)?) {
        return None;
    }
    let step = id % 1023 + 1;
    let mut slot = id & 1023;
    let mut found = None;
    for _ in 0..1024 {
        let row = ctx + 0x1cc + slot * 8;
        let node = rd(ram, row + 4)?;
        if node == 0 { break; }
        if rd(ram, row)? == id {
            if found.is_some() || !(0x100000..0x1ffff80).contains(&node) { return None; }
            found = Some(node);
        }
        slot = (slot + step) & 1023;
    }
    found
}

fn cstr(ram: &[u8], p: u32) -> Option<&[u8]> {
    if !(0x100000..0x2000000).contains(&p) {
        return None;
    }
    let b = ram.get(p as usize..)?;
    b.get(..b.iter().take(1024).position(|&x| x == 0)?)
}

struct Bank<'a> {
    ram: &'a [u8],
    rows: &'a [u8],
}
impl<'a> Bank<'a> {
    fn new(ram: &'a [u8], get: u32) -> Option<Self> {
        let (p, n) = menu_sites::bank_for_get(ram, get)?;
        Some(Self {
            ram,
            rows: ram.get(p as usize..(p + n * 16) as usize)?,
        })
    }
    fn row(&self, id: u32) -> Option<&[u8]> {
        self.rows.chunks_exact(16).find(|r| r[4..8] == id.to_le_bytes())
    }
    fn ptr(&self, id: u32) -> Option<u32> {
        rd(self.row(id)?, 0)
    }
    fn raw(&self, id: u32) -> Option<&[u8]> {
        cstr(self.ram, self.ptr(id)?)
    }
    fn copy(&self, id: u32) -> Option<String> {
        decode(self.raw(id)?)
    }
    fn caption(&self, ptr: u32, id: u32) -> Option<bool> {
        Some(ptr == self.ptr(id)? ||
            crate::kbm_prompts::prompt_original(self.ram, ptr) == Some(self.raw(id)?))
    }
    fn cross(&self, id: u32) -> Option<String> {
        decode(self.raw(id)?.strip_prefix(&[0x10])?)
    }
}

fn decode(b: &[u8]) -> Option<String> {
    // All supported controls are split out separately. Reject unhandled
    // formatting instead of printing the name of a pad button as prose.
    if b.iter().any(|b| matches!(b, 0x10..=0x19)) {
        return None;
    }
    orbit_notices::decode(b, false)
}

fn ready() -> bool {
    crate::orbit_passage::eligible()
}

fn panel(body: String, hint: Option<String>) -> Panel {
    Panel {
        title: None,
        body,
        hint,
        prefix: String::new(),
        keyboard: crate::kbm_prompts::keyboard().then(|| crate::kbm_prompts::response_key(0x40)),
        terminal: false,
        memorial: false,
    }
}

// [C] SCES-52456. Draw table entries contain a branch, followed by
// addiu a0,zero,id. The signed +12 alternate belongs to the active bank.
fn progress(ram: &[u8], draw: u32, state: u32) -> Option<Panel> {
    if !matches!(rd(ram, state)?, 2 | 3) {
        return None;
    }
    let msg = rd(ram, crate::nm1_native::MSG_W)?;
    let (off, base, alt) = match msg {
        9 | 10 => (0xf8, 0x1ad, 0x1754),
        16 | 17 => (0x100, 0x1ae, 0x1755),
        _ => return None,
    };
    let r = |a| rd(ram, a).unwrap_or_default();
    let table = nm3_hand::hi_lo(&r, draw + 0x54, draw + 0x5c);
    if table >= 0x2000000
        || rd(ram, table + 4 * (msg - 3))? != draw + off
        || rd(ram, draw + off + 4)? != (0x24040000 | base)
        || rd(ram, draw + 0x320)? >> 26 != 3
        || rd(ram, draw + 0x70)? >> 26 != 3
    {
        return None;
    }
    let get = nm3_hand::jal_of(&r, draw + 0x70);
    let resolve = nm3_hand::jal_of(&r, draw + 0x320);
    if resolve != get + 0x98
        || rd(ram, resolve + 0x10)? >> 26 != 3
        || nm3_hand::jal_of(&r, resolve + 0x10) != get
    {
        return None;
    }
    let bank = Bank::new(ram, get)?;
    let pad = rd(ram, 0x1d52fc)?;
    if !(0x100000..0x1fff000).contains(&pad) {
        return None;
    }
    let id = if *ram.get((pad + 0x550) as usize)? == 0 {
        base
    } else {
        if rd(bank.row(base)?, 12)? & 0xffff != alt {
            return None;
        }
        alt
    };
    bank.copy(id)?;
    Some(panel(String::new(), None))
}

pub(crate) fn progress_owner(ram: &[u8]) -> bool {
    use crate::nm1_native as title;
    crate::pause_root::draw::front_record(ram, 0x1da188)
        || (crate::pause_root::draw::enabled() && rd(ram, 0x306d40) == Some(1)
            && title::BOX_HEAD.iter().enumerate().all(|(i, &v)|
                rd(ram, title::BOX_H + i as u32 * 4) == Some(v)))
}

pub(crate) fn front(c: &Cpu, field: u64) -> Option<u64> {
    if !ready() || !crate::modern2_title::enabled() {
        return None;
    }
    let ram = &c.mem.ram;
    use crate::pause_root::draw::front_record;
    let p = match c.pc {
        0x3b82e8 if progress_owner(ram) => {
            progress(ram, 0x3b8390, nm1_slots::BOX)?
        }
        // [C] The 0x08 edge in title Options opens the directional adjustment box.
        0x3b9c58 if front_record(ram, 0x1da168) && c.g(31) as u32 == 0x3b5c00 => {
            let gp = c.g(28) as u32;
            if gp != 0x1dc8b0
                || rd(ram, 0x1d89e4)? != 5
                || rd(ram, 0x1da174)? != 0x3b5890
                || rd(ram, gp - 0x3cf4)? != 0
                || rd(ram, gp - 0x3cf8)? != 1
            {
                return None;
            }
            let bank = Bank::new(ram, 0x3823d0)?;
            if !bank.caption(rd(ram, gp - 0x3cec)?, 0x8de)?
                || !bank.caption(rd(ram, gp - 0x3ce8)?, 0x8df)?
                || cstr(ram, rd(ram, gp - 0x3ce4)?)? != bank.raw(0xb3b)?
            {
                return None;
            }
            // 3b9e18 writes zero as the second caption; only Cross is painted.
            panel(bank.copy(0xb3b)?, Some(bank.cross(0x8de)?))
        }
        _ => return None,
    };
    publish(c, field, p)
}

pub(crate) fn pause(c: &Cpu, field: u64, draw: u32, state: u32) -> Option<u64> {
    if c.pc != draw || !ready() {
        return None;
    }
    publish(c, field, progress(&c.mem.ram, draw, state)?)
}

pub(crate) fn inscription(c: &Cpu, field: u64) -> Option<u64> {
    let ram = &c.mem.ram;
    if c.pc != 0x423b58
        || c.g(31) as u32 != 0x40418c
        || !ready()
        || rd(ram, 0x1d545c)? != 3
        || rd(ram, 0x1e8f00)? != 10
    {
        return None;
    }
    let sp = c.g(29) as u32;
    if !(0x100000..0x1fffff0).contains(&sp) || rd(ram, sp)? != 0 || rd(ram, sp + 8)? != 1 {
        return None;
    }
    let bank = Bank::new(ram, 0x407d28)?;
    if c.g(6) as u32 != bank.ptr(0x18cb)? || !bank.caption(c.g(11) as u32, 0x8de)? {
        return None;
    }
    let raw = bank.raw(0x18cb)?;
    let mut lines = Vec::new();
    for line in raw.split(|&v| v == 1) {
        if !line.is_empty() {
            lines.push(decode(line)?);
        }
    }
    if lines.is_empty() {
        return None;
    }
    let mut p = panel(lines.join("\n"), Some(bank.cross(0x8de)?));
    p.memorial = true;
    publish(c, field, p)
}
