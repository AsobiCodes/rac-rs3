use super::{N, rd};
use crate::kbm_prompts as keys;
use ee_oracle::cpu::Cpu;
use rac_engine::{
    input::glyph_text,
    ui::{
        GlyphSet,
        popup::{self, At, Popup, Row},
        prim::{Prim, Rect, Symbol},
        retail_text::{Line, Place, Span},
    },
    viewer::Gpu,
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Batch {
    pic: u64,
    lines: Vec<Line>,
    owned: Vec<String>,
    sources: Vec<u32>,
    callers: Vec<u32>,
    texts: Vec<Option<Whole>>,
}

/// The whole string a line was cut from (`kbm_prompts::whole`).
#[derive(Clone)]
struct Whole {
    from: u32,
    skip: u32,
    rows: Arc<[Row]>,
}

fn whole(ram: &[u8], addr: u32) -> Option<Whole> {
    let (from, skip, bytes) = keys::whole(ram, addr)?;
    let mut rows: Vec<Row> = Vec::new();
    // One of the game's line marks is a space here, two begin a new paragraph.
    let mut at = 0;
    while at < bytes.len() {
        let end = bytes[at..].windows(2).position(|w| w == [1, 1]).map_or(bytes.len(), |i| at + i);
        let row = decode(&bytes[at..end]);
        if !row.is_empty() { rows.push(row); }
        at = end + bytes[end..].iter().take_while(|&&b| b == 1).count();
    }
    Some(Whole { from, skip, rows: rows.into() })
}

/// Lines of the text that stand in `rect` (shares of the picture).
pub(super) fn fills(pic: u64, rect: [f32; 4]) -> bool {
    let ring = LINES.lock().unwrap_or_else(|e| e.into_inner());
    ring[pic as usize % N].as_ref().filter(|b| b.pic == pic)
        .is_some_and(|b| b.lines.iter().any(|l| l.place != Place::Row && within(l, rect)))
}

fn within(line: &Line, [l, t, w, h]: [f32; 4]) -> bool {
    let [x, y] = [line.xy[0] / 1280., line.xy[1] / 720.];
    x >= l - 0.015 && x <= l + w + 0.015 && y >= t - 0.025 && y < t + h
}

/// A pop-up in the making: the texts of one box, each once.
#[derive(Default)]
struct Block {
    rows: Vec<Row>,
    from: Vec<u32>,
    alpha: f32,
}

impl Block {
    fn add(&mut self, line: &Line, text: Option<&Whole>) {
        self.alpha = self.alpha.max(line.alpha);
        match text {
            Some(t) if self.from.contains(&t.from) => (),
            // Only the later part of a long text is on show: its lines as the game cuts them.
            Some(t) if t.skip > 2 => self.rows.push(line.spans.clone()),
            Some(t) => {
                self.from.push(t.from);
                self.rows.extend(t.rows.iter().cloned());
            }
            None => self.rows.push(line.spans.clone()),
        }
    }
    fn paint(self, out: &mut Vec<Prim>, face: Option<u32>, heading: bool, g: &Gpu, at: At) -> Option<Rect> {
        let p = Popup { heading: heading && self.rows.len() > 1, rows: self.rows, face, sign: false, alpha: self.alpha };
        popup::paint(out, &p, g.config.width, g.config.height, at).map(|r| r.0)
    }
}

static LINES: Mutex<[Option<Batch>; N]> = Mutex::new([const { None }; N]);

pub(super) fn begin(pic: u64) {
    let mut ring = LINES.lock().unwrap_or_else(|e| e.into_inner());
    if pic == 1 {
        ring.fill_with(|| None);
    }
    ring[pic as usize % N] = Some(Batch {
        pic,
        ..Default::default()
    });
}

fn input(b: u8) -> Span {
    let index = (b - 16) as usize;
    if keys::keyboard() {
        let key = match b {
            0x18 => glyph_text::stick_name(true),
            0x19 => "Mouse".into(),
            _ => glyph_text::glyph_bit(b)
                .map(keys::live_name)
                .unwrap_or_default(),
        };
        if !key.is_empty() {
            return Span::Key(key.trim_matches(['[', ']']).into());
        }
    }
    if let Some(&symbol) = [
        Symbol::Cross,
        Symbol::Circle,
        Symbol::Triangle,
        Symbol::Square,
    ]
    .get(index)
    {
        let glyphs = GlyphSet::from_index(crate::pc_prompts::style());
        return Span::Pad(glyphs.glyph(keys::physical_symbol(symbol)));
    }
    Span::Key(["L1", "R1", "L2", "R2", "L", "R"][index - 4].into())
}

fn flush(out: &mut Vec<Span>, s: &mut String) {
    if !s.is_empty() {
        out.push(Span::Text(std::mem::take(s)));
    }
}

pub(super) fn decode(bytes: &[u8]) -> Vec<Span> {
    if let Some(copy)=crate::pc_save::copy(bytes) {return vec![Span::Text(copy)]}
    let bytes = &*keys::button_words(bytes);
    let mut out = Vec::new();
    let mut s = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        match b {
            0 => break,
            1 => s.push(' '),
            // A key's name, marked by `kbm_prompts::whole`.
            2 => {
                let n = bytes[i..].iter().position(|&b| b == keys::NAME[1]).unwrap_or(bytes.len() - i);
                flush(&mut out, &mut s);
                out.push(Span::Key(String::from_utf8_lossy(&bytes[i..i + n]).trim_matches(['[', ']']).into()));
                i = (i + n + 1).min(bytes.len());
            }
            0x10..=0x19 => {
                flush(&mut out, &mut s);
                out.push(input(b));
            }
            0x80 if i < bytes.len() => {
                s.push(crate::l10n::accent(bytes[i]));
                i += 1;
            }
            b'[' => {
                let name = bytes[i..]
                    .iter()
                    .take(17)
                    .position(|&b| b == b']')
                    .and_then(|n| std::str::from_utf8(&bytes[i..i + n]).ok());
                let idx = name.and_then(|n| {
                    [
                        "X", "O", "TRIANGLE", "SQUARE", "L1", "R1", "L2", "R2", "L", "R",
                    ]
                    .iter()
                    .position(|k| k.eq_ignore_ascii_case(n))
                });
                if let (Some(n), Some(k)) = (name, idx) {
                    flush(&mut out, &mut s);
                    out.push(input(16 + k as u8));
                    i += n.len() + 1;
                } else {
                    s.push('[')
                }
            }
            32..=126 => s.push(b as char),
            _ => (), // inline colours and font controls
        }
    }
    flush(&mut out, &mut s);
    out
}

pub(super) fn capture(c: &Cpu, pic: u64) {
    let ram = &c.mem.ram;
    let addr = c.g(5) as u32;
    let alpha = (c.g(4) as u32 >> 24) as f32 / 128.;
    let count = (c.g(6) as u32 as usize).min(4096);
    if alpha == 0. || count == 0 {
        return;
    }
    let Some(source) = ram.get(addr as usize..) else {
        return;
    };
    let limit = source.len().min(count);
    let bytes = &source[..source[..limit]
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(limit)];
    let bytes = keys::prompt_original(ram, addr).unwrap_or(bytes);
    let [x, y, _, sy] = [12usize, 13, 14, 15].map(|i| f32::from_bits(c.f[i]));
    if ![x, y, sy].into_iter().all(f32::is_finite) {
        return;
    }
    let w = rd(ram, 0x1d4bc0).unwrap_or(512).clamp(320, 1024) as f32;
    let h = rd(ram, 0x1d4bc4).unwrap_or(448).clamp(320, 576) as f32;
    let anchor = [x * 1280. / w, y * 720. / h];
    let text = if crate::pause_root::paused() { None } else { whole(ram, addr) };
    // A sentence that names a button is no prompt.
    let long = text.as_ref().is_some_and(|t| t.skip > 0
        || t.rows.iter().flatten().map(|s| if let Span::Text(t) = s { t.chars().count() } else { 0 }).sum::<usize>() > 60);
    let mut ring = LINES.lock().unwrap_or_else(|e| e.into_inner());
    let Some(batch) = ring[pic as usize % N].as_mut().filter(|v| v.pic == pic) else {
        return;
    };
    for (i, raw) in bytes.split(|&v| v == 1).enumerate() {
        let spans = decode(raw);
        if spans.is_empty() {
            continue;
        }
        let place = if !long && spans.iter().any(|s| !matches!(s, Span::Text(_))) {
            Place::Prompt
        } else if crate::pause_root::paused() {
            Place::Row
        } else if anchor[1] > 510. {
            Place::Subtitle
        } else if anchor[1] < 180. {
            Place::Banner
        } else {
            Place::Message
        };
        let height = (sy.abs() * 28.).clamp(17., 32.);
        let xy = [anchor[0], anchor[1] + i as f32 * height * 1.15];
        let line = Line {
            spans,
            xy,
            place,
            alpha: alpha.min(1.),
            height,
        };
        if rac_engine::draw_gate::diagnostic() {
            eprintln!(
                "ui-text field={pic} caller={:x} place={place:?} alpha={alpha} spans={:?}",
                c.g(31),
                line.spans
            );
        }
        if batch.sources.contains(&addr) { continue; }
        let len = batch.lines.len();
        line.push(&mut batch.lines);
        if batch.lines.len()>len { batch.callers.push(c.g(31) as u32); batch.texts.push(text.clone()); }
    }
}

pub(crate) fn owned_source(pic:u64, addr:u32) {
    let mut ring=LINES.lock().unwrap_or_else(|e|e.into_inner());
    if let Some(b)=ring[pic as usize % N].as_mut().filter(|v|v.pic==pic) {
        b.sources.push(addr);
    }
}

pub(crate) fn rows(pic:u64)->Vec<Line> {
    let ring=LINES.lock().unwrap_or_else(|e|e.into_inner());
    ring[pic as usize % N].as_ref().filter(|v|v.pic==pic)
        .map(|b|b.lines.clone()).unwrap_or_default()
}

pub(crate) fn panel(pic: u64, p: &rac_engine::ui::hud::Panel) {
    let mut ring = LINES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(b) = ring[pic as usize % N].as_mut().filter(|v| v.pic == pic) {
        b.owned
            .extend(p.lines.iter().filter(|s| !s.is_empty()).cloned());
    }
}

pub(super) fn draw(g: &mut Gpu, pic: u64) {
    let mut scene = g.ui_gpu.scene().unwrap_or_default().to_vec();
    // Fetch before taking LINES. The simulation visits instruments first.
    let (trim, boxes, counter) = super::instruments::with(pic, |b| (b.trim.clone(), b.boxes.clone(), b.counter.clone())).unwrap_or_default();
    let ring = LINES.lock().unwrap_or_else(|e| e.into_inner());
    let Some(batch) = ring[pic as usize % N].as_ref().filter(|b| b.pic == pic) else {
        return;
    };
    // A native page lays out its own title, body, prices and controller
    // hints. PAL wraps them into different runs, so string equality alone
    // cannot suppress the duplicate text layer.
    if g.ui_gpu.orbit.scheduled() || crate::pause_root::owned_picture(pic)
        || crate::pause_root::paused() || crate::upgrade::orbit_busy()
        || rac_engine::achievements::is_open()
        || scene.iter().any(|p|matches!(p,Prim::Backdrop{..})) {
        if rac_engine::draw_gate::diagnostic() {
            eprintln!("ui-page-owner field={pic} generic-excluded={}",batch.lines.len());
        }
        return;
    }
    let before = scene.len();
    let clean = |s: &str| {
        s.chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase()
    };
    let scale = rac_engine::ui::kit::Scale::fit(g.config.width, g.config.height);
    let mut blocks: Vec<Block> = boxes.iter().map(|_| Block::default()).collect();
    let mut loose: Vec<Block> = Vec::new();
    let talk = boxes.iter().position(|b| b.talk);
    for ((line,caller),text) in batch.lines.iter().zip(&batch.callers).zip(&batch.texts) {
        if line.place==Place::Row {continue;}
        let key = clean(&line.label());
        // The HUD writes this count beside its picture.
        if counter.as_ref().is_some_and(|(value,_)| *value == key) && line.place == Place::Subtitle && line.xy[0] > 640. {
            continue;
        }
        // One half of a pair ("11 / 100"), or a prompt whose key stands in a cap of its own.
        let covers = |t: &str| {
            let whole = clean(t);
            whole.split_once('/').is_some_and(|(a, b)| key.bytes().all(|c| c.is_ascii_digit()) && (a == key || b == key))
                || whole.chars().count() > 3 && key.strip_suffix(whole.as_str()).is_some_and(|k| (1..=6).contains(&k.chars().count()))
        };
        if !key.is_empty() && (batch.owned.iter().any(|t| covers(t))
            || scene[..before].iter().any(|p| matches!(p, Prim::Text(t) if covers(&t.text)))) { continue; }
        if !key.is_empty()
            && (batch.owned.iter().any(|t| {
                let whole=clean(t);
                whole == key || (key.starts_with('/') && key.len()>1
                    && key[1..].bytes().all(|c|c.is_ascii_digit()) && whole.ends_with(&key))
            })
                || scene[..before]
                    .iter()
                    .any(|p| matches!(p,Prim::Text(t) if clean(&t.text)==key)))
        {
            continue;
        }
        // A box of the game: its texts as one pop-up. The radio's lines may reach out of its frame.
        let home = boxes.iter().position(|b| within(line, b.rect))
            .or(talk.filter(|_| line.xy[1] > 360. && line.place != Place::Banner && line.xy[0] < 960.));
        if let Some(i) = home {
            if !key.is_empty() || line.spans.iter().any(|s| !matches!(s, Span::Text(_))) { blocks[i].add(line, text.as_ref()); }
            continue;
        }
        // The reward, radio and exhibit readers already paint a native
        // surround. Preserve each PAL row inside it without a second plate.
        if matches!(line.place, Place::Message | Place::Subtitle) {
            let [x, y] = [line.xy[0] / 1280., line.xy[1] / 720.];
            if let Some(&[left, top, w, h]) = trim.iter().find(|&&[l,t,w,h]| {
                x >= l - 0.015 && x <= l + w + 0.015 && y >= t - 0.025 && y < t + h
            }) {
                let mut row = line.clone();
                row.place = Place::Row;
                let units = row.width(1.).max(1.);
                let width = w * scale.win_w / scale.s;
                row.height = row.height.min((width - 20.) / units).min(popup::TEXT * 0.5).max(13.);
                let cx = ((left + w * 0.5) * scale.win_w - scale.ox) / scale.s;
                let y = y.clamp(top, top + h);
                row.xy = [cx - units * row.height * 0.5, (y * scale.win_h - scale.oy) / scale.s];
                let from = scene.len();
                row.paint(&mut scene);
                // "Mission Accomplished." over its rewards is a heading.
                let inside = |l: &&Line| {
                    let [x, y] = [l.xy[0] / 1280., l.xy[1] / 720.];
                    x >= left - 0.015 && x <= left + w + 0.015 && y >= top - 0.025 && y < top + h && !l.label().trim().is_empty()
                };
                let first = batch.lines.iter().filter(inside).min_by(|a, b| a.xy[1].total_cmp(&b.xy[1]));
                let head = line.label().trim().ends_with(['.', '!', ':']) && !line.label().trim().ends_with("...");
                if head && batch.lines.iter().filter(inside).count() > 1 && first.is_some_and(|l| l.xy == line.xy) {
                    for p in &mut scene[from..] {
                        if let Prim::Text(t) = p { t.colour = rac_engine::ui::prim::Rgba { a: t.colour.a, ..rac_engine::ui::prim::Rgba::rgb(0xffb83d) }; }
                    }
                }
                continue;
            }
        }
        // Keep clear of the HUD corners, notice strip, bottom radar and
        // centre reticle. Never paint a second translation over a native run.
        if scene[..before].iter().any(|p|matches!(p,Prim::Text(t) if t.colour.a>0 && t.y>=175. && t.y<555.)) {continue;}
        if key.is_empty() { continue; }
        if let Some(t) = text && let Some(b) = loose.iter_mut().find(|b| b.from.contains(&t.from)) { b.add(line, Some(t)); continue; }
        if rac_engine::draw_gate::diagnostic() {
            eprintln!("ui-generic field={pic} caller={caller:x} text={:?} spans={:?}",line.label(),line.spans);
        }
        let mut b = Block::default();
        b.add(line, text.as_ref());
        loose.push(b);
    }
    drop(ring);
    for (b, home) in blocks.into_iter().zip(&boxes) {
        let [_, t, _, h] = home.rect;
        let edge = |v: f32| (v * scale.win_h - scale.oy) / scale.s;
        let at = if home.talk { At::Foot } else if home.foot && talk.is_none() { At::Foot } else if home.foot { At::Above(edge(t + h).min(520.)) } else { At::Below(edge(t)) };
        let heading = b.rows.first().is_some_and(|r| {
            let first = r.iter().map(|s| if let Span::Text(t) = s { t.as_str() } else { "" }).collect::<String>();
            let first = first.trim();
            first.ends_with(['.', '!', ':']) && !first.ends_with("...")
        });
        b.paint(&mut scene, home.face, heading && !home.talk, g, at);
    }
    let mut next = 206.;
    for b in loose {
        if next > 292. && next < 414. { next = 414.; }
        if next > 526. { break; }
        if let Some(r) = b.paint(&mut scene, None, false, g, At::Below(next)) { next = r.bottom() + 7.; }
    }
    if scene.len() != before {
        g.ui_gpu.set_scene(scene);
    }
}
