//! PAL L24 exhibit text. This callback is independent of the pause/modal state.
use super::{decode, panel, publish, rd, ready, Bank, Cpu};
use rac_engine::draw_gate::{Owned, Row};

const WRAPPER: u32 = 0x41cef8;
const RETURN: u32 = 0x34aee8;
const TEXT: u32 = 0x16a4;

pub(crate) fn register(rows: &mut Vec<Row>, owned: Owned) {
    rows.push(Row {
        entry: WRAPPER,
        len: 0x8c,
        hash: 0xa234d28af976c720,
        from: Some(RETURN),
        kind: "c14-exhibit",
        owned,
        logic: Some(crate::pause_root::draw::world_args),
    });
}

pub(crate) fn capture(c: &Cpu, field: u64) -> Option<u64> {
    let ram = &c.mem.ram;
    let sp = c.g(29) as u32;
    // The local rectangle was copied to sp+10. The caller passes only a
    // body. Decline a new format, any footer, or an absent HUD heap.
    if c.pc != WRAPPER
        || c.g(31) as u32 != RETURN
        || !ready()
        || rd(ram, 0x1d545c)? != 24
        || !(0x100000..0x1fc0000).contains(&rd(ram, 0x1d67c8)?)
        || !(0x100050..=0x1ffffc0).contains(&sp)
        || c.g(4) as u32 != sp + 0x10
        || c.g(5) as u32 != 0x80f0f0f0
        || c.g(7) as u32 != 1
        || c.g(8) as u32 != 0
        || c.g(9) as u32 != u32::MAX
        || c.g(10) as u32 != 0
        || c.g(11) as u32 != 0
        || rd(ram, sp)? != 0
        || rd(ram, sp + 8)? != 0
        || rd(ram, 0x34aeb0)? != 0x0c100af2
        || rd(ram, RETURN - 8)? != 0x0c1073be
        || rd(ram, 0x2b0fa0)? != TEXT
    {
        return None;
    }
    let bank = Bank::new(ram, 0x402bc8)?;
    if c.g(6) as u32 != bank.ptr(TEXT)? {
        return None;
    }
    let raw = bank.raw(TEXT)?;
    if raw.is_empty() || raw.len() > 511 {
        return None;
    }
    // Preserve PAL hard breaks. Anything the existing reader cannot
    // represent keeps its original paint, including unsupported scripts.
    let mut lines = Vec::new();
    for line in raw.split(|&v| v == 1) {
        lines.push(decode(line)?);
    }
    let body = lines.join("\n");
    if body.trim().is_empty() {
        return None;
    }
    publish(c, field, panel(body, None))
}
