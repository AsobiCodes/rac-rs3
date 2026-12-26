//! L1 4c2a80 sets 480026/2b. 4c1838 gates 480033/34 separately.
//! Resolve all four from the current heap, including visibility and the
//! caption on slot 2. Never substitute current-offer or the pending click.
use super::{Bank, cstr, decode, panel, publish, ready};
use crate::{nm3_hand, pause_root::rd};
use ee_oracle::cpu::Cpu;
use rac_engine::ui::orbit::interrupt::Panel;

fn nodes(ram: &[u8], ctx: u32) -> Option<[u32; 4]> {
    let get = |id| super::widget(ram, ctx, id);
    Some([get(0x480026)?, get(0x48002b)?, get(0x480033)?, get(0x480034)?])
}

fn visible(ram: &[u8], node: u32) -> Option<bool> {
    Some(rd(ram, node + 12)? & 1 != 0)
}
fn copy(ram: &[u8], node: u32, layout: bool) -> Option<&[u8]> {
    let ptr = if layout {
        let obj = rd(ram, node + 0x2c)?;
        if !(0x100000..0x1ffff80).contains(&obj) { return None; }
        rd(ram, obj + 16)?
    } else {
        rd(ram, node + 60)?
    };
    crate::kbm_prompts::prompt_original(ram, ptr).or_else(|| cstr(ram, ptr))
}

fn notice(bank: &Bank<'_>, body: u32, hint: u32) -> Option<Panel> {
    let raw = copy(bank.ram, body, true)?;
    let id = [
        0x17f4, 0x1b90, 0x17f7, 0x17f8, 0x17fd, 0x1802, 0x1803, 0x1804, 0x5c5,
    ]
    .into_iter()
    .find(|&id| bank.raw(id) == Some(raw))?;
    let button = if visible(bank.ram, hint)? {
        if copy(bank.ram, hint, false)? != bank.raw(0x8d2)? {
            return None;
        }
        Some(bank.cross(0x8d2)?)
    } else {
        None
    };
    // 1b90 takes the default response branch, not the 01b8 comparison.
    if button.is_some() != (id != 0x17f4) {
        return None;
    }
    Some(panel(decode(raw)?, button))
}

fn offer(bank: &Bank<'_>, base: u32, body: u32, hint: u32) -> Option<Panel> {
    let ram = bank.ram;
    let n = rd(ram, base + 0x740)?;
    let index = rd(ram, base + 0x80)?;
    if n > 66 || index >= n {
        return None;
    }
    let row = base + 0x140 + index * 20;
    if *ram.get((row + 0x13) as usize)? != 1
        || *ram.get((row + 0x12) as usize)? == 1
        || !visible(ram, body)?
    {
        return None;
    }
    let (heading, text) = if rd(ram, base + 0x744)? == 0 {
        (0x1807, 0x17fa)
    } else {
        (0x1808, 0x1b94)
    };
    if copy(ram, body, true)? != bank.raw(text)? {
        return None;
    }
    let mut p = panel(bank.copy(text)?, None);
    p.terminal = true;
    p.title = Some(bank.copy(heading)?);
    if visible(ram, hint)? {
        let raw = copy(ram, hint, false)?;
        if raw != bank.raw(0x17fb)? {
            return None;
        }
        let split = raw.iter().position(|&v| v == 0x10)?;
        p.prefix = if split == 0 {
            String::new()
        } else {
            decode(&raw[..split])?
        };
        p.hint = Some(decode(&raw[split + 1..])?);
    }
    Some(p)
}

// Called only inside M's already owned native shop tree, slot 27.
// This does not grant ownership to any additional vendor tree or model.
pub(crate) fn vendor(c: &Cpu, field: u64, base: u32, selector: u32) -> Option<u64> {
    if !ready() || c.g(16) as u32 != 27 {
        return None;
    }
    let ram = &c.mem.ram;
    if rd(ram, base + 8)? != 1
        || rd(ram, base + 0x50)? != 0
        || rd(ram, selector + 0x60)? != 0x240414ec
        || rd(ram, selector + 0x68)? >> 26 != 3
    {
        return None;
    }
    let [body, hint, message, button] = nodes(ram, c.g(5) as u32)?;
    let get = nm3_hand::jal_of(&|a| rd(ram, a).unwrap_or_default(), selector + 0x68);
    let bank = Bank::new(ram, get)?;
    let p = if visible(ram, message)? {
        notice(&bank, message, button)?
    } else {
        offer(&bank, base, body, hint)?
    };
    publish(c, field, p)
}

pub(crate) fn popup_active(ram: &[u8], s: crate::vendor_native::Site) -> bool {
    let h = s.handler;
    let r = |a| rd(ram, a).unwrap_or_default();
    if r(h + 0x2c) >> 16 != 0x3c02 || r(h + 0x30) >> 16 != 0x8c42 || r(h + 0x34) != 0x2c420002 {
        return false;
    }
    let popup = nm3_hand::hi_lo(&r, h + 0x2c, h + 0x30);
    matches!(r(popup), 2..=4)
}

// Preserve the original pad on the scan row and while a vendor box
// is consuming Cross. Never enqueue Buy/Leave, synthesize bits, or
// alter a card result. L1 4bd4e0 and 4bd644..50, not the pending click.
pub(crate) fn retail_pad(ram: &[u8], s: crate::vendor_native::Site) -> bool {
    if !ready()
        || rd(ram, s.base + 0x50) != Some(0)
        || rd(ram, s.base + 8) != Some(1)
        || rd(ram, s.base) != Some(1)
    {
        return false;
    }
    if popup_active(ram, s) { return true; }
    let r = |a| rd(ram, a).unwrap_or_default();
    let sel = r(s.base + 0x80);
    let count = r(s.base + 0x740);
    count <= 66
        && sel < count
        && r(s.base + 0x84) == 0
        && ram.get((s.base + 0x153 + sel * 20) as usize) == Some(&1)
}
