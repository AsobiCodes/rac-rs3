//! C13. Only the exact PAL paint calls contribute to the corresponding picture.
mod lists;
mod paint;
mod sites;
use crate::pause_root::rd;
use ee_oracle::cpu::Cpu;
use rac_engine::{draw_gate::Row, viewer::Gpu};
use std::sync::Mutex;

#[derive(Clone)]
enum Ink {
    Credit {
        lines: Vec<String>,
        x: f32,
        y: f32,
        height: f32,
        opacity: f32,
        heading: bool,
        trail: bool,
    },
    Terminal { title: String, rows: [String; 5] },
    Hacker {
        text: String,
        x: f32,
        y: f32,
        sx: f32,
        sy: f32,
    },
    Card {
        lines: Vec<String>,
        hint: bool,
    },
}
const N: usize = 64;
static PICTURES: Mutex<[Option<(u64, Vec<Ink>)>; N]> = Mutex::new([const { None }; N]);
pub(crate) fn begin(field: u64) {
    if !crate::pause_root::draw::configured() && !crate::retail_ui::active() {
        return;
    }
    let mut ring = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    if rac_engine::serve::first(field) == 0 {
        ring.fill_with(|| None);
    }
    ring[field.wrapping_add(1) as usize % N] = None;
}

pub(crate) fn draw(g: &mut Gpu, number: u64, movie: bool) {
    if movie || !crate::pause_root::draw::enabled() || crate::omni_pc::modal() {
        return;
    }
    let ink = {
        let ring = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        // The Hacker batches strings before the two GS page flips that
        // display its pause backing. Other C13 pages use the normal stamp.
        let at = |f: u64| ring[f as usize % N].as_ref().filter(|(n,_)| *n == f);
        let mut pieces = Vec::new();
        if let Some((_, ink)) = at(number) {
            pieces.extend(ink.iter().filter(|p| !matches!(p, Ink::Terminal { .. })).cloned());
        }
        if let Some((_, ink)) = number.checked_sub(2).and_then(at) {
            pieces.extend(ink.iter().filter(|p| matches!(p, Ink::Terminal { .. })).cloned());
        }
        if pieces.is_empty() { return; }
        pieces
    };
    let mut out = g.ui_gpu.scene().map(|s| s.to_vec()).unwrap_or_default();
    for piece in ink {
        paint::append(&mut out, piece)
    }
    g.ui_gpu.set_scene(out);
}

pub(crate) fn register(rows: &mut Vec<Row>, owned: fn(&Cpu, &'static str) -> Option<u64>) {
    let mut add = |entry, len, hash, from, kind| {
        rows.push(Row {
            entry,
            len,
            hash,
            from: Some(from),
            kind,
            owned,
            logic: None,
        })
    };
    for &(_, anim, entry, len, hash, _, _) in sites::ROLLS {
        for delta in [0x200, 0x41c, 0x4ac, 0x5c4, 0x69c] {
            add(entry, len, hash, anim + delta, "c13-roll");
        }
    }
    if hacker_enabled() {
        for from in [0x50d4cc, 0x50d540, 0x3ff10c] {
            add(0x3fd658, 0x890, 0x825a400128b0314f, from, "c13-hacker");
        }
    }
    add(0x38fdf8, 0x970, 0x323a5b73ce78337b, 0x381f54, "c13-card");
    add(0x38ebc8, 0x890, 0x9b5ec4196d9279d6, 0x381fcc, "c13-hint");
}

pub(crate) fn capture(c: &Cpu, field: u64, kind: &str) -> Option<u64> {
    if !crate::orbit_passage::eligible() {
        return None;
    }
    let ink = match kind {
        "c13-roll" => credit(c)?,
        "c13-hacker" => hacker(c)?,
        "c13-card" | "c13-hint" => card(c, kind == "c13-hint")?,
        _ => return None,
    };
    let number = field.checked_add(1)?;
    let mut ring = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    let slot = ring[number as usize % N].get_or_insert_with(|| (number, Vec::new()));
    if slot.0 != number {
        return None;
    }
    if let Some(piece) = ink {
        slot.1.push(piece)
    }
    Some(field)
}

fn raw(ram: &[u8], p: u32) -> Option<&[u8]> {
    if !(0x100000..0x2000000).contains(&p) {
        return None;
    }
    let bytes = ram.get(p as usize..)?;
    bytes.get(..bytes.iter().take(2048).position(|&b| b == 0)?)
}

// [C] 01 is the roll's explicit line break. Consume accents in pairs first.
// [b159 P12c-1] An unknown letter is a gap (l10n::letter): one letter must not take the whole page away.
fn copy(bytes: &[u8]) -> Option<Vec<String>> {
    let mut lines = vec![String::new()];
    let mut it = bytes.iter().copied();
    while let Some(b) = it.next() {
        let ch = match b {
            1 => {
                lines.push(String::new());
                continue;
            }
            8..=15 => continue,
            32..=126 => b as char,
            128 => crate::l10n::letter(it.next()?),
            _ => return None,
        };
        lines.last_mut()?.push(ch);
    }
    lines.iter().any(|s| !s.trim().is_empty()).then_some(lines)
}

fn entry(ram: &[u8], bank: u32, n: u32, id: u32) -> Option<u32> {
    if !(0x100000..0x2000000).contains(&bank) || !(1..=16384).contains(&n) {
        return None;
    }
    let row = ram
        .get(bank as usize..(bank + n * 16) as usize)?
        .chunks_exact(16)
        .find(|r| rd(r, 4) == Some(id))?;
    rd(row, 0)
}

fn half(ram: &[u8], at: u32) -> Option<i32> {
    Some(rd(ram, at)? as i16 as i32)
}

// [C] 3ff240 -> 3ffed0 / 3ffc88 / 3ff570 -> 3ff9f0. Keep the original
// animation, timer, integer projection, header rules, photos and fade passes.
// Outer None runs PAL. Inner None folds a verified duplicate into our shadow.
fn credit(c: &Cpu) -> Option<Option<Ink>> {
    let ram = &c.mem.ram;
    let ra = c.g(31) as u32;
    let level = rd(ram, 0x1d545c)?;
    let &(_, anim, _, _, _, roll, fade) = sites::ROLLS
        .iter()
        .find(|&&(k, _, t, ..)| k == level && t == c.pc)?;
    let delta = ra.checked_sub(anim)?;
    let heading = matches!(delta, 0x5c4 | 0x69c);
    if !matches!(delta, 0x200 | 0x41c | 0x4ac | 0x5c4 | 0x69c) {
        return None;
    }
    let index = half(ram, roll + 0x22)?;
    if !(0..17).contains(&index) {
        return None;
    }
    let group = roll + 0x390 + index as u32 * 40;
    let cursor = u32::try_from(half(ram, roll + 0x24)?).ok()?;
    let first = rd(ram, group + 4)?.checked_add(cursor)?;
    let end = rd(ram, group + 8)?.min(first.checked_add(rd(ram, group + 0x1c)?.checked_sub(1)?)?);
    if !(0x1fdd..=0x20e9).contains(&first) || end < first || end - first >= 10 {
        return None;
    }
    let bank = rd(ram, roll + 12)?;
    let n = rd(ram, roll + 16)?;
    let p = c.g(6) as u32;
    let id = if heading {
        rd(ram, group)?
    } else {
        (first..=end).find(|&id| entry(ram, bank, n, id) == Some(p))?
    };
    if entry(ram, bank, n, id) != Some(p) {
        return None;
    }
    let lines = copy(raw(ram, p)?)?;
    let rect = c.g(4) as u32 & 0x01ff_ffff;
    let x = half(ram, rect + 8)? as f32;
    let y = half(ram, rect + 10)? as f32;
    let height = if heading {
        rd(ram, group + 0x14)?
    } else {
        rd(ram, group + 0x20)?
    };
    let width = rd(ram, 0x1d4bc0)? as f32;
    let fade = f32::from_bits(rd(ram, fade)?);
    if !fade.is_finite() || !(320.0..=1024.0).contains(&width) || !(1..=320).contains(&height) {
        return None;
    }
    if matches!(delta, 0x41c | 0x5c4) || (delta == 0x200 && c.g(16) as u32 == 1) {
        return Some(None);
    }
    let tint = c.g(5) as u32;
    let trail = delta == 0x200
        && matches!(c.g(16) as u32, 2 | 3)
        && rd(ram, (c.g(29) as u32 & 0x01ff_ffff) + 0x30)? != 0;
    let opacity = ((tint >> 24) as f32 / 112.).min(1.) * (1. - fade.clamp(0., 1.));
    Some(Some(Ink::Credit {
        lines,
        x: x * 1280. / width,
        y: y * 720. / 416.,
        height: height as f32 * 720. / 416.,
        opacity,
        heading,
        trail,
    }))
}

// [C] L3. The final glyph call has the projected coordinates. Resolve the
// three nodes anew, including the hidden bit, even on the first Start edge.
fn hacker(c: &Cpu) -> Option<Option<Ink>> {
    // The pause title can be batched with the game hints. Identify its
    // complete text run, not the five other strings from this same caller.
    if c.g(31) as u32 == 0x3ff10c {
        let r = &c.mem.ram;
        if rd(r, 0x1d545c)? != 3 || c.g(5) as u32 != 0x1e1d50 { return None; }
        let bytes = raw(r, c.g(5) as u32)?;
        let (b, n) = crate::menu_sites::bank_for_get(r, 0x407d28)?;
        if bytes != raw(r, entry(r,b,n,0x15e8)?)? || c.g(6) as usize != bytes.len() { return None; }
        let text = copy(bytes)?.join(" ");
        if text.is_empty() || text.chars().count() > 26 { return None; }
        let mut rows = std::array::from_fn(|_| String::new());
        for (i, dst) in rows.iter_mut().enumerate() {
            let b = raw(r, 0x1e1bd0 + 0x40 * i as u32)?;
            if b.is_empty() || b.len() >= 64 { return None; }
            *dst = crate::orbit_notices::decode(b, crate::kbm_prompts::keyboard())?;
        }
        return Some(Some(Ink::Terminal { title: text, rows }));
    }
    let ram = &c.mem.ram;
    if rd(ram, 0x1d545c)? != 3 || !matches!(c.g(31) as u32, 0x50d4cc | 0x50d540) {
        return None;
    }
    let node = c.g(16) as u32;
    if !(0x100000..0x1ffff80).contains(&node) || rd(ram, node + 60)? != c.g(5) as u32 {
        return None;
    }
    let rows = crate::menu_sites::active_entries(ram, 0x46d018)?;
    for id in 0x4a000e..=0x4a0010 {
        let rec = rows.chunks_exact(8).find(|b| rd(b, 0) == Some(id))?;
        let p = rd(rec, 4)?;
        if !(0x100000..0x1ffff80).contains(&p)
            || rd(ram, p + 12)? & 1 == 0
            || (id == 0x4a000e && p != node)
        {
            return None;
        }
    }
    let (b, n) = crate::menu_sites::bank_for_get(ram, 0x407d28)?;
    let bytes = raw(ram, c.g(5) as u32)?;
    if bytes != raw(ram, entry(ram, b, n, 0x15e8)?)? {
        return None;
    }
    let [x, y, sx, sy] = [12usize, 13, 14, 15].map(|i| f32::from_bits(c.f[i]));
    let width = rd(ram, 0x1d4bc0)? as f32;
    let height = rd(ram, 0x1d4bc4)? as f32;
    if !(320.0..=1024.0).contains(&width)
        || !(320.0..=576.0).contains(&height)
        || !(0.0..width).contains(&x)
        || !(0.0..height).contains(&y)
        || !(0.1..=4.0).contains(&sx)
        || !(0.1..=4.0).contains(&sy)
    {
        return None;
    }
    Some(Some(Ink::Hacker {
        text: copy(bytes)?.join(" "),
        x: x * 1280. / width,
        y: y * 720. / height,
        sx,
        sy,
    }))
}

// [C] The body and the delayed hint are distinct paints. No predicted timer.
fn card(c: &Cpu, hint: bool) -> Option<Option<Ink>> {
    let ram = &c.mem.ram;
    let phase_addr = (c.g(28) as u32).checked_sub(0x7220)?;
    let id = match rd(ram, phase_addr)? {
        2 => 0x1fdb,
        3 => 0x1fd9,
        _ => return None,
    };
    if hint && rd(ram, phase_addr.checked_add(4)?)? < 76 {
        return None;
    }
    let p = entry(
        ram,
        rd(ram, 0x1d99a0)?,
        rd(ram, 0x31ccac)?,
        if hint { 0x24f } else { id },
    )?;
    if c.g(if hint { 5 } else { 6 }) as u32 != p {
        return None;
    }
    Some(Some(Ink::Card {
        lines: copy(raw(ram, p)?)?,
        hint,
    }))
}

// Short captions travel with the original Copy facts, never in a last-seen
// language cache. Embedded controller prefixes are handled by the kit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Labels<const N: usize>([[u8; 128]; N]);
impl<const N: usize> Labels<N> {
    pub(crate) fn get(&self, i: usize) -> &str {
        std::str::from_utf8(&self.0[i])
            .unwrap_or_default()
            .trim_end_matches('\0')
    }
    fn read(ram: &[u8], bank: (u32, u32), ids: [u32; N]) -> Option<Self> {
        let mut out = Self([[0; 128]; N]);
        for (i, id) in ids.into_iter().enumerate() {
            let s = word(ram, bank, id)?;
            out.0[i].get_mut(..s.len())?.copy_from_slice(s.as_bytes());
        }
        Some(out)
    }
}
// [b159 P12d-1] With the lock's rows (retail_ui.rs); RAC3_MODERN_HACKER=1 / 0 still forces it on / off.
fn hacker_enabled() -> bool {
    match std::env::var("RAC3_MODERN_HACKER").as_deref() {
        Ok("0") => false,
        Ok("1") => true,
        _ => crate::retail_ui::requested(),
    }
}

pub(crate) fn cinema_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::retail_ui::active() || *ON.get_or_init(|| std::env::var("RAC3_MODERN_CINEMA").is_ok_and(|v| v == "1"))
}

pub(crate) fn enabled() -> bool {
    crate::pause_root::draw::enabled() && crate::orbit::enabled()
}
fn word(ram: &[u8], (b, n): (u32, u32), id: u32) -> Option<String> {
    let s = raw(ram, entry(ram, b, n, id)?)?;
    let s = match s.first()? {
        0x10..=0x19 => &s[1..],
        _ => s,
    };
    Some(copy(s)?.join(" ").trim().to_owned())
}
fn tables(ram: &[u8]) -> Option<(u32, u32, u32)> {
    let l = rd(ram, 0x1d545c)?;
    lists::TABLES
        .iter()
        .find(|r| r.0 == l)
        .map(|&(_, a, b, c)| (a, b, c))
}
pub(crate) fn special(ram: &[u8], root: u32) -> Option<Labels<4>> {
    let (a, _, _) = tables(ram)?;
    let mut ids = [0x1c1, 0x139e, 0x101, 0x1c2];
    for (i, id) in ids.iter_mut().enumerate() {
        let row = a + i as u32 * 16;
        if rd(ram, row)? != *id {
            return None;
        }
        if *ram.get(row as usize + 4)? == 0 {
            *id = 0x1c8
        }
    }
    Labels::read(ram, crate::menu_sites::text_bank(ram, root)?, ids)
}
pub(crate) fn child(ram: &[u8], root: u32, f: &mut crate::modern2_sp::Facts) -> Option<()> {
    use crate::modern2_sp::Kind::*;
    let id = match f.kind {
        Cheats => 0x1c1,
        Skins => 0x139e,
        Skills => 0x101,
        Cinema => 0x1c2,
        Movies => 0x1c3,
        _ => return Some(()),
    };
    let bank = crate::menu_sites::text_bank(ram, root)?;
    f.pal_title = Some(word(ram, bank, id)?);
    if f.kind == Cheats {
        // [C] 4804d0..6d4 populates seven rows. Cross updates +0d and the
        // live list style at 48094c. Do not generate a notification.
        let level = rd(ram, 0x1d545c)?;
        let &(_, base) = lists::CHEATS.iter().find(|r| r.0 == level)?;
        if f.names.len() != 7 || f.extra.len() != 7 {
            return None;
        }
        f.pal_toggle = Some(word(ram, bank, 0xff)?);
        f.pal_cancel = Some(word(ram, bank, 0x177)?);
        for (i, id) in [0x18d0, 0x16c6, 0xe3a, 0x18d1, 0x16c8, 0xe38, 0x16c9]
            .into_iter()
            .enumerate()
        {
            let row = base + 24 * i as u32;
            if rd(ram, row)? != id {
                return None;
            }
            let unlocked = *ram.get(row as usize + 12)? != 0;
            if unlocked {
                let active = *ram.get(row as usize + 13)? != 0;
                let state = word(ram, bank, if active { 0x175 } else { 0x176 })?;
                f.extra[i] = format!("{}  {}", f.extra[i], state);
            } else {
                f.names[i] = word(ram, bank, 0x1c8)?;
            }
        }
        f.desc = word(ram, bank, 0x1bf)?;
    }
    if f.kind == Skills {
        f.pal_unknown = Some(word(ram, bank, 0x16ce)?);
    }
    if f.kind == Cinema {
        let (_, a, _) = tables(ram)?;
        if f.cur >= 3 || f.names.len() != 3 {
            return None;
        }
        for (i, expected) in [0x1c4, 0x1c3, 0x1c0].into_iter().enumerate() {
            let row = a + 24 * i as u32;
            if rd(ram, row)? != expected || rd(ram, row + 8)? != i as u32 {
                return None;
            }
            let live = *ram.get(row as usize + 0x14)? != 0;
            f.names[i] = word(ram, bank, if live { expected } else { 0x1c8 })?;
            if f.cur == i {
                if live {
                    f.pal_photo = cinema_photo(ram, root, i);
                }
                f.desc = if live {
                    word(ram, bank, rd(ram, row + 4)?)?
                } else {
                    String::new()
                };
            }
        }
    }
    Some(())
}
pub(crate) fn options(ram: &[u8]) -> Option<Labels<5>> {
    if !enabled() {
        return None;
    }
    let (_, _, a) = tables(ram)?;
    let ids = [0x143, 0x144, 0x18c8, 0xcbd, 0x14a];
    for (i, id) in ids.into_iter().enumerate() {
        if rd(ram, a + i as u32 * 16)? != id {
            return None;
        }
    }
    Labels::read(ram, crate::pause_root::draw::active_bank(ram)?, ids)
}
pub(crate) fn comic(ram: &[u8], root: u32, rows: u32) -> Option<Labels<6>> {
    let ids = [0x2cc, 0xcbb, 0x100, 0x15e8, 0x124, 0xcd5];
    for (i, id) in ids[..3].iter().enumerate() {
        if rd(ram, rows + i as u32 * 16 + 4)? != *id {
            return None;
        }
    }
    Labels::read(ram, crate::menu_sites::text_bank(ram, root)?, ids)
}

pub(crate) fn bulk(ram: &[u8], b: u32, n: u32) -> Option<[String; 9]> {
    let t = |id| word(ram, (b, n), id);
    Some([
        t(0x8cc)?,
        t(0x8cb)?,
        t(0x8d0)?,
        t(0x8e2)?,
        t(0x8df)?,
        t(0x8cd)?,
        t(0x1868)?,
        t(0x8f5)?,
        t(0x8cf)?,
    ])
}

// [C] Constructor 49c2b8..318 chooses 4e0009, one-based index. Reuse
// Photo's PAL PIF2 decoder only for the current visible, completed request.
fn cinema_photo(
    ram: &[u8],
    root: u32,
    selected: usize,
) -> Option<std::sync::Arc<crate::icons::Img>> {
    let rows = crate::menu_sites::active_entries(ram, root)?;
    let rec = rows.chunks_exact(8).find(|r| rd(r, 0) == Some(0x4e0009))?;
    let p = rd(rec, 4)?;
    if !(0x100000..0x1ffff80).contains(&p)
        || rd(ram, p + 12)? & 1 == 0
        || rd(ram, p + 0x48)? != selected as u32 + 1
    {
        return None;
    }
    crate::menu_sites::Photo::default().read(ram, p)
}

pub(crate) fn show_photo(f: &crate::modern2_sp::Facts) -> Option<u32> {
    const ID: u32 = 0xb849;
    static LAST: Mutex<Option<std::sync::Arc<crate::icons::Img>>> = Mutex::new(None);
    let pic = f.pal_photo.as_ref()?;
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if !last.as_ref().is_some_and(|p| p.as_ref() == pic.as_ref())
        || !rac_engine::ui::images::has(ID)
    {
        crate::icons::put(ID, (**pic).clone());
        *last = Some(pic.clone());
    }
    Some(ID)
}
