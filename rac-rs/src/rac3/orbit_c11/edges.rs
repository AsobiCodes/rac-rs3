//! Read-only accents. Returning None from the observing gate is essential:
//! the complete retail editor, model and timed lettering still paint.
use super::{Bank, cstr, rd, ready};
use ee_oracle::cpu::Cpu;
use rac_engine::ui::{orbit::interrupt::Edge, prim::Prim};
use std::sync::Mutex;

static EDGES: Mutex<[Option<(u64, Edge)>; super::N]> = Mutex::new([None; super::N]);

pub(super) fn clear(field: u64) {
    let mut ring = EDGES.lock().unwrap_or_else(|e| e.into_inner());
    if rac_engine::serve::first(field) == 0 {
        ring.fill(None);
    }
    ring[field.wrapping_add(1) as usize % super::N] = None;
}

pub(super) fn append(out: &mut Vec<Prim>, number: u64) -> bool {
    let item = EDGES.lock().unwrap_or_else(|e| e.into_inner())[number as usize % super::N];
    let Some((_, edge)) = item.filter(|(n, _)| *n == number) else {
        return false;
    };
    rac_engine::ui::orbit::interrupt::edge(out, edge);
    true
}

fn show(field: u64, edge: Edge) {
    let mut ring = EDGES.lock().unwrap_or_else(|e| e.into_inner());
    let pic = field.wrapping_add(1);
    ring[pic as usize % super::N] = Some((pic, edge));
}

pub(crate) fn demo(c: &Cpu, field: u64) -> Option<()> {
    let ram = &c.mem.ram;
    if !ready()
        || c.pc != 0x38fdf8
        || c.g(31) as u32 != 0x382320
        || c.g(28) as u32 != 0x1dc8b0
        || rd(ram, 0x1d5690)? != 9
        || rd(ram, 0x1d568c)? != 1
    {
        return None;
    }
    let bank = Bank::new(ram, 0x3823d0)?;
    let tick = rd(ram, 0x1d5694)?;
    if tick > 151 || c.g(6) as u32 != bank.ptr(0x1700)? {
        return None;
    }
    show(field, Edge::Demo(tick));
    Some(())
}

fn text(ram: &[u8], ctx: u32, id: u32) -> Option<&[u8]> {
    let node = super::widget(ram, ctx, id)?;
    if rd(ram, node + 12)? & 1 == 0 {
        return None;
    }
    cstr(ram, rd(ram, node + 60)?)
}

pub(crate) fn phoenix(c: &Cpu, field: u64, slot: u32) -> Option<()> {
    if c.pc != 0x50afd8 || c.g(31) as u32 != 0x502bc4 || !matches!(slot, 0 | 27) {
        return None;
    }
    let ram = &c.mem.ram;
    if rd(ram, 0x1d545c)? != 3 || !ready() {
        return None;
    }
    let ctx = c.g(5) as u32;
    if !(0x100000..0x1ffd000).contains(&ctx) {
        return None;
    }
    let bank = Bank::new(ram, 0x407d28)?;
    if slot == 0 {
        if text(ram, ctx, 0xb000e)? != bank.raw(0x18c2)? {
            return None;
        }
        let mut filled = 0u8;
        for i in 0..8 {
            if text(ram, ctx, 0xb000f + i)? != bank.raw(0x177b)? {
                return None;
            }
            let ch = text(ram, ctx, 0xb0017 + i)?;
            if ch.len() != 1 || !ch[0].is_ascii_graphic() && ch[0] != b' ' {
                return None;
            }
            if ch[0] != b' ' {
                filled |= 1 << i;
            }
        }
        show(field, Edge::Editor(filled));
    } else {
        let v = 0x2428c0;
        if rd(ram, v + 8)? != 1
            || rd(ram, v)? > 2
            || rd(ram, v + 0x50)? != 2
            || rd(ram, v + 0x84)? != 0
            || text(ram, ctx, 0x480014)? != bank.raw(0x8cc)?
            || text(ram, ctx, 0x480015)? != bank.raw(0x100)?
        {
            return None;
        }
        show(field, Edge::Ship);
    }
    Some(())
}
