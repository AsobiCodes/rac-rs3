//! Capture only on the PAL draw path. No stack search, input polling or state advancement.
use super::{N, rd, text};
use crate::kbm_prompts as keys;
use ee_oracle::cpu::Cpu;
use rac_engine::{
    ui::{
        kit::Scale,
        orbit::screens::{self, Face, Sheet},
        popup,
        prim::{Prim, Rect},
        retail_text::Span,
    },
    viewer::Gpu,
};
use std::sync::Mutex;
use winit::event::{ElementState, MouseButton, WindowEvent};

mod shops;
pub(crate) use shops::mods_label;

#[derive(Default)]
struct Frame {
    pic: u64,
    primary: Option<Sheet>,
    save_owned: bool,
    tutorial: bool,
    messages: Vec<(u32, Sheet, f32)>,
    // Only the current transaction's own text can silence a generic line.
    submitted: Vec<String>,
    primary_sources: Vec<u32>,
}
static FRAMES: Mutex<[Option<Frame>; N]> = Mutex::new([const { None }; N]);

fn with<T>(pic: u64, f: impl FnOnce(&mut Frame) -> T) -> Option<T> {
    let mut ring = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(ring[pic as usize % N].as_mut().filter(|v| v.pic == pic)?))
}

pub(super) fn begin(pic: u64) {
    let mut ring = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
    if pic == 1 {
        ring.fill_with(|| None);
        clear();
        PRESS.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
    ring[pic as usize % N] = Some(Frame {
        pic,
        ..Default::default()
    });
}

fn raw(c: &Cpu, p: u32) -> Option<&[u8]> {
    let r = &c.mem.ram;
    if let Some(b) = keys::prompt_original(r, p) {
        return Some(b);
    }
    let bytes = match p {
        0x70000000..=0x70003fff => c.mem.spr.get((p - 0x70000000) as usize..)?,
        0x80000..=0x1ffffff => r.get(p as usize..)?,
        _ => return None,
    };
    bytes.get(..bytes.iter().take(4096).position(|&b| b == 0)?)
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn label(row: &[Span]) -> String {
    row.iter()
        .filter_map(|s| match s {
            Span::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

fn body(sheet: &mut Sheet, bytes: &[u8]) {
    // PAL accent 80 01 is a single letter. Only an unescaped 01 ends a line.
    let mut i = 0;
    let mut start = 0;
    while i < bytes.len() {
        match bytes[i] {
            0x80 => {
                i += 2;
                continue;
            }
            1 => {
                sheet.rows.push(text::decode(&bytes[start..i]));
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < bytes.len() {
        sheet.rows.push(text::decode(&bytes[start..]));
    }
}

fn caption(sheet: &mut Sheet, bytes: &[u8]) {
    let Some((pos, &code)) = bytes.iter().enumerate().find(|(_, v)| matches!(**v, 0x10..=0x13)) else {
        body(sheet, bytes);
        return;
    };
    let bit = [0x40, 0x20, 0x10, 0x80][(code - 16) as usize];
    let mut row = text::decode(&bytes[..pos]);
    if pos > 0 && !bytes[pos - 1].is_ascii_whitespace() {
        row.push(Span::Text(" ".into()));
    }
    if keys::keyboard() {
        let k = if bit == 0x80 {
            keys::live_name(bit)
        } else {
            keys::response_key(bit)
        };
        row.push(Span::Key(k.trim_matches(['[', ']']).into()));
    } else {
        row.extend(text::decode(&[code]));
    }
    if bytes.get(pos + 1).is_some_and(|v| !v.is_ascii_whitespace()) {
        row.push(Span::Text(" ".into()));
    }
    row.extend(text::decode(&bytes[pos + 1..]));
    sheet.actions.push((bit, row));
}

fn register(pic: u64, sheet: Sheet, sources: Vec<u32>) {
    if sheet.rows.iter().all(Vec::is_empty) && sheet.actions.is_empty() && sheet.heading.is_empty() {
        return;
    }
    with(pic, |f| {
        if rac_engine::draw_gate::diagnostic() {
            eprintln!(
                "ui-screen field={pic} owner={:?} rows={} actions={}",
                std::mem::discriminant(&sheet.face),
                sheet.rows.len(),
                sheet.actions.len()
            );
        }
        f.primary_sources = sources;
        f.submitted.clear();
        f.submitted.push(clean(&sheet.heading));
        for row in sheet.rows.iter().chain(sheet.actions.iter().map(|(_, r)| r)) {
            f.submitted.push(clean(&label(row)));
        }
        f.primary = Some(sheet);
    });
}

// L1 436150 -> 4cdf20..4ce098. Body a2, then t3 and caller sp+0.
// sp+8 selects vertical spacing. Each response names its own button.
fn panel(c: &Cpu) -> Option<Sheet> {
    let sp = c.g(29) as u32 & 0x1ffffff;
    let ram = &c.mem.ram;
    let heap = (rd(ram, c.pc + 4)? << 16).wrapping_add_signed(rd(ram, c.pc + 8)? as i16 as i32);
    if rd(ram, heap)? == 0 || !(0x100000..0x1fffff0).contains(&sp) {
        return None;
    }
    let mut s = Sheet::default();
    let bytes = raw(c, c.g(6) as u32)?;
    body(&mut s, bytes);
    if c.g(11) as u32 != 0 {
        caption(&mut s, raw(c, c.g(11) as u32)?);
        let second = rd(ram, sp)?;
        if second != 0 {
            caption(&mut s, raw(c, second)?);
        }
    }
    Some(s)
}

pub(super) fn observe(c: &Cpu, pic: u64, site: &str) {
    let sheet = match site {
        "panel" => panel(c),
        "tree" => shops::read(c),
        "demo" => demo(c),
        "start" => start(c),
        _ => None,
    };
    if let Some(sheet) = sheet {
        let sources = match site {
            "panel" => vec![
                c.g(6) as u32,
                c.g(11) as u32,
                rd(&c.mem.ram, c.g(29) as u32 & 0x1ffffff).unwrap_or_default(),
            ],
            "start" => vec![c.g(5) as u32],
            "demo" => vec![c.g(6) as u32],
            _ => Vec::new(),
        };
        // The text hand must still know these source pointers, even when
        // the PC owns the outcome and there is no generic panel to paint.
        let hidden = site=="panel" && crate::pc_save::owned_panel(&c.mem.ram);
        register(pic, sheet, sources);
        if hidden {
            let tutorial=crate::pause_root::draw::profile_dialog(&c.mem.ram)
                .and_then(|a|rd(&c.mem.ram,a))==Some(2);
            // Keep the source and its captions as a suppression key through the end
            // of the field. Removing primary discarded the duplicate-line guard.
            with(pic, |f| { f.save_owned=true; f.tutorial|=tutorial; });
            if std::env::var_os("RAC_E47").is_some() {
                eprintln!("pc-save: suppressed PAL panel field={pic}");
            }
        }
    }
}

fn demo(c: &Cpu) -> Option<Sheet> {
    let ram = &c.mem.ram;
    let tick = rd(ram, 0x1d5694)?;
    if rd(ram, 0x1d5690)? != 9 || rd(ram, 0x1d568c)? != 1 || tick > 151 {
        return None;
    }
    let mut s = Sheet {
        face: Face::Demo(tick as f32 / 151.),
        ..Sheet::default()
    };
    body(&mut s, raw(c, c.g(6) as u32)?);
    Some(s)
}

fn start(c: &Cpu) -> Option<Sheet> {
    let r = &c.mem.ram;
    if rd(r, 0x1d4d40)? != 1 || rd(r, 0x1d545c)? != u32::MAX || c.g(4) as u32 >> 24 == 0 {
        return None;
    }
    let mut row = text::decode(raw(c, c.g(5) as u32)?);
    let key = if keys::keyboard() {
        keys::live_name(0x800)
    } else {
        "START".into()
    };
    row.insert(0, Span::Key(key));
    row.insert(1, Span::Text("  ".into()));
    Some(Sheet {
        face: Face::Start(*r.get(0x1439fd)? != 0),
        actions: vec![(0x800, row)],
        ..Sheet::default()
    })
}

// Both branches print the live line vector, after formatting and timer checks.
// The return PCs differ by 0xc0. The parent stores its active slot in s2.
// A complete queue slot may exceed the small HUD notice's three lines.
// Take its already formatted runs before cutting the whole bracket painter.
pub(super) fn notice_slot(c: &Cpu, pic: u64) -> Option<()> {
    let slot = c.g(4) as u32;
    let r = &c.mem.ram;
    let level = rd(r, crate::addrs::CUR_LEVEL)?;
    let base = rd(r, crate::orbit_passage::message_heap(level)?)?.checked_add(0x1fca8 + 0x4610)?;
    let offset = slot.checked_sub(base)?;
    if offset > 4 * 0x230 || offset % 0x230 != 0 || !(0x100000..=0x1fffd00).contains(&slot) {
        return None;
    }
    let count = rd(r, slot + 0x190)?;
    let alpha = ((rd(r, rd(r, slot + 12)?)? >> 24) as f32 / 128.).min(1.);
    let visible = f32::from_bits(rd(r, rd(r, slot + 4)?)?);
    if !(1..=16).contains(&count) || alpha <= 0. || !(0. < visible && visible <= 1.) {
        return None;
    }
    let mut sheet = Sheet { face: Face::Notice, ..Sheet::default() };
    for i in 0..count {
        let p = rd(r, slot + 0x1b8 + 4 * i)?;
        if !(slot + 0x88..slot + 0x188).contains(&p) { return None; }
        let bytes = raw(c, p)?;
        if bytes.len() >= (slot + 0x188 - p) as usize { return None; }
        body(&mut sheet, bytes);
    }
    with(pic, |f| {
        f.messages.retain(|(p, _, _)| *p != slot);
        f.messages.push((slot, sheet, alpha));
    })
}

pub(super) fn letter(c: &Cpu, pic: u64, notice: bool) -> bool {
    let ptr = c.g(5) as u32;
    if notice {
        let slot = c.g(18) as u32;
        let r = &c.mem.ram;
        if !(0x100000..=0x1fffd00).contains(&slot) {
            return false;
        }
        let count = rd(r, slot + 0x190).unwrap_or_default();
        if !(1..=16).contains(&count) || !(0..count).any(|i| rd(r, slot + 0x1b8 + 4 * i) == Some(ptr)) {
            return false;
        }
        let Some(bytes) = raw(c, ptr) else {
            return false;
        };
        let alpha = ((c.g(4) as u32 >> 24) as f32 / 128.).min(1.);
        if alpha == 0. || bytes.is_empty() {
            return true;
        }
        return with(pic, |f| {
            let item = if let Some(found) = f.messages.iter_mut().find(|m| m.0 == slot) {
                found
            } else {
                f.messages.push((
                    slot,
                    Sheet {
                        face: Face::Notice,
                        ..Sheet::default()
                    },
                    alpha,
                ));
                f.messages.last_mut().unwrap()
            };
            body(&mut item.1, bytes);
            item.2 = item.2.max(alpha);
        })
        .is_some();
    }
    with(pic, |f| {
        let Some(s) = &f.primary else {
            return false;
        };
        if ptr != 0 && f.primary_sources.contains(&ptr) {
            return true;
        }
        let Some(bytes) = raw(c, ptr) else {
            return false;
        };
        if let Face::Slots { cells, .. } = &s.face {
            let node = c.g(16) as u32;
            if (0x100000..0x1ffff80).contains(&node)
                && rd(&c.mem.ram, node + 60) == Some(ptr)
                && (bytes == b"-" || cells.iter().any(|v| v.as_bytes() == bytes))
            {
                return true;
            }
        }
        let piece = text::decode(&bytes[..bytes.len().min(c.g(6) as u32 as usize)]);
        let key = clean(&label(&piece));
        if key.is_empty() {
            return piece
                .iter()
                .any(|p| !matches!(p, Span::Text(_)) && s.actions.iter().any(|(_, row)| row.contains(p)));
        }
        f.submitted
            .iter()
            .any(|t| t == &key || (key.len() >= 4 && t.contains(&key)))
            || (key.len() >= 4 && f.submitted.concat().contains(&key))
    })
    .unwrap_or(false)
}

fn present(sheet: &Sheet, scene: &[Prim]) -> bool {
    let printed: String = scene
        .iter()
        .filter_map(|p| match p {
            Prim::Text(t) if t.colour.a > 0 => Some(clean(&t.text)),
            _ => None,
        })
        .collect();
    let mut any = false;
    for s in std::iter::once(sheet.heading.clone())
        .chain(sheet.rows.iter().map(|r| label(r)))
        .chain(sheet.actions.iter().map(|(_, r)| label(r)))
    {
        let key = clean(&s);
        if key.is_empty() {
            continue;
        }
        any = true;
        if !printed.contains(&key) {
            return false;
        }
    }
    any
}

pub(super) fn save_owned(pic:u64)->bool {
    with(pic,|f|f.save_owned).unwrap_or_default()
}

pub(crate) fn tutorial(pic:u64)->bool {
    with(pic,|f|f.tutorial).unwrap_or_default()
}

pub(super) fn draw(g: &mut Gpu, pic: u64) {
    if save_owned(pic) {return;}
    let Some((panel, messages)) = with(pic, |f| (f.primary.clone(), f.messages.clone())) else {
        return;
    };
    if panel.is_none() && messages.is_empty() {
        return;
    }
    let mut out = g.ui_gpu.scene().unwrap_or_default().to_vec();
    let before = out.len();
    // Spoken replies have to clear the moving controls in both lanes.
    // Read the displayed packet only, including after a missed input.
    let lane = super::instruments::with(pic, |b| !b.boards.is_empty() || !b.cues.is_empty())
        .unwrap_or(false);
    let mut bottom = if lane {
        let v = rac_engine::ui::kit::Scale::fit(g.config.width, g.config.height);
        ((0.38 * v.win_h - v.oy) / v.s).clamp(204., 304.)
    } else { 566. }; // above the weapon's and the health's groups
    for (_, s, alpha) in messages.iter().rev() {
        if !present(s, &out[..before]) {
            let first = s.rows.first().map(|r| label(r)).unwrap_or_default();
            let heading = s.rows.len() > 1 && first.trim_end().ends_with(['!', ':', '.']) && !first.trim_end().ends_with("...");
            let note = popup::Popup { rows: s.rows.clone(), heading, alpha: *alpha, ..popup::Popup::default() };
            if let Some((r, _)) = popup::paint(&mut out, &note, g.config.width, g.config.height, popup::At::Above(bottom)) {
                bottom = r.y - 8.;
            }
        }
    }
    if let Some(s) = panel {
        if !present(&s, &out[..before]) || matches!(s.face, Face::Start(_) | Face::Slots { .. }) {
            let (hits, _) = screens::paint(&mut out, &s, 1., 560.);
            if !hits.is_empty() {
                *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = Some((pic, hits));
            }
        }
    }
    if out.len() != before {
        g.ui_gpu.set_scene(out);
    }
}

static SHOWN: Mutex<Option<(u64, Vec<Rect>)>> = Mutex::new(None);
static PRESS: Mutex<Option<(u64, usize)>> = Mutex::new(None);

pub(crate) fn shown() -> bool {
    super::active() && SHOWN.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

pub(super) fn clear() {
    *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn click(pos: Option<(f32, f32)>, win: (u32, u32), event: &WindowEvent) -> bool {
    if !matches!(
        event,
        WindowEvent::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Left,
            ..
        }
    ) || !super::active()
        || crate::omni_pc::modal()
    {
        return false;
    }
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    let Some((pic, hits)) = shown.as_ref() else {
        return false;
    };
    if let Some((x, y)) = pos {
        let (x, y) = Scale::fit(win.0, win.1).to_design(x, y);
        if let Some(index) = hits.iter().position(|r| r.contains(x, y)) {
            *PRESS.lock().unwrap_or_else(|e| e.into_inner()) = Some((*pic, index));
        }
    }
    true
}

// Feed exactly one press to PAL. Drop clicks across a page, item or binding change.
pub(crate) fn input(field: u64, shut: bool, buttons: &mut u16) {
    let Some((pic, index)) = PRESS.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    if shut || !super::locked(field) || field.wrapping_sub(pic) >= N as u64 {
        return;
    }
    let Some(Some(old)) = with(pic, |f| f.primary.clone()) else {
        return;
    };
    if with(field, |f| f.primary.as_ref() == Some(&old)) == Some(true) {
        if let Some((mask, _)) = old.actions.get(index) {
            *buttons |= mask;
        }
    }
}
