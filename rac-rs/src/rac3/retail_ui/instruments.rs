//! Locked-field presentation. EE hands collect semantics, the GS worker can
//! supply only explicitly requested source art, the presenter owns the atlas.
use super::{N, art::Images, bound, local_area, rd, widgets};
use ee_oracle::cpu::Cpu;
use rac_engine::{
    ui::{
        instruments::{Contact, Gauge, Instruments, Sign},
        prim::Rgba,
    },
    viewer::Gpu,
};
use std::sync::Mutex;
use rac_engine::ui::accents::{self, Accent, Cue};

/// A box of the game that `text.rs` paints as a pop-up.
#[derive(Clone)]
pub(super) struct TextBox {
    pub rect: [f32; 4],
    pub face: Option<u32>,
    /// The radio's or a hint's.
    pub talk: bool,
    pub foot: bool,
}

#[derive(Default)]
pub(super) struct Batch {
    pub pic: u64,
    pub wheel_bound: bool,
    pub damage: Option<f32>,
    pub trim: Vec<[f32; 4]>,
    pub counter: Option<(String, [f32; 2])>,
    dialogue: Vec<[f32; 4]>,
    pub boxes: Vec<TextBox>,
    fitted: bool,
    pub children: Vec<(u32, &'static str)>,
    pub portraits: Vec<super::portraits::Source>,
    pub accents: Vec<Accent>,
    pub boards: Vec<Accent>,
    pub front: Vec<Accent>,
    pub cues: Vec<([f32;4],f32,Cue)>,
    wheel: Option<(u32, f32, f32)>,
    pub hud: Instruments,
    pub images: Images,
    pub map: local_area::Area,
}
static RING: Mutex<[Option<Batch>; N]> = Mutex::new([const { None }; N]);
pub(super) fn begin(pic: u64) {
    let mut ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    if pic == 1 {
        ring.fill_with(|| None)
    }
    ring[pic as usize % N] = Some(Batch {
        pic,
        ..Default::default()
    });
}
pub(super) fn with<T>(pic: u64, f: impl FnOnce(&mut Batch) -> T) -> Option<T> {
    let mut ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    let b = ring[pic as usize % N].as_mut().filter(|b| b.pic == pic)?;
    Some(f(b))
}
pub(super) fn pending(pic: u64) -> bool {
    with(pic, |b| b.images.pending() || !b.portraits.is_empty()).unwrap_or(false)
}
pub(super) fn resolve(pic: u64, vram: &[u8]) {
    if vram.len() == 4 << 20 {
        with(pic, |b| { b.images.resolve(vram); super::portraits::resolve(b,vram); });
    }
}
pub(super) fn ink(abgr: u32) -> Rgba {
    let [r, g, b, a] = abgr.to_le_bytes().map(|n| n.saturating_mul(2));
    Rgba { r, g, b, a }
}
pub(super) fn float(r: &[u8], a: u32) -> Option<f32> {
    let v = f32::from_bits(rd(r, a)?);
    v.is_finite().then_some(v)
}
pub(super) fn size(r: &[u8]) -> Option<[f32; 2]> {
    let w = rd(r, 0x1d4bc0)?;
    let h = rd(r, 0x1d4bc4)?;
    ((320..=1024).contains(&w) && (240..=576).contains(&h)).then_some([w as f32, h as f32])
}
/// The colour says who it is: red = an enemy, the navigation call = where to go, any other = a friend.
pub(super) fn contact([x, y, w, h]: [f32; 4], colour: u32, nav: bool) -> Contact {
    let c = ink(colour);
    let sign = if nav { Sign::Goal } else if c.r > 120 && c.r as u32 > 2 * c.g.max(c.b) as u32 { Sign::Enemy } else { Sign::Friend };
    Contact { at: [x + w * 0.5, y + h * 0.5], sign, alpha: c.a as f32 / 255. }
}
fn blip(c: &Cpu, b: &mut Batch, nav: bool) -> Option<()> {
    // 26 3283ac / 328ac8: after clipping, heading and mirror, before GS.
    let [w, h] = size(&c.mem.ram)?;
    let [x, y, dx, dy] = [4, 5, 6, 7].map(|i| c.g(i) as i32 as f32);
    let kind = if nav { 4 } else { c.g(18) as u32 };
    if !(1..=4).contains(&kind)
        || (!nav && kind == 4)
        || !(1.0..=64.).contains(&dx)
        || !(1.0..=64.).contains(&dy)
        || x + dx < 0.
        || y + dy < 0.
        || x > w
        || y > h
    {
        return None;
    }
    let colour = rd(&c.mem.ram, c.g(29) as u32)?;
    if rac_engine::draw_gate::diagnostic() {
        eprintln!(
            "ui-contact field={} kind={kind} x={x} y={y} w={dx} h={dy} abgr={colour:08x}",
            b.pic
        );
    }
    b.hud.contacts.push(contact([x / w, y / h, dx / w, dy / h], colour, nav));
    Some(())
}
// 07 408748: one semantic panel, not seven independently reskinned strips.
// The hand is shared between parent methods; the bound RA identifies each.
fn frame(c: &Cpu, b: &mut Batch, role: &str) -> Option<()> {
    let [w, h] = size(&c.mem.ram)?;
    let [top, bottom, left, right] = [4, 5, 6, 7].map(|i| c.g(i) as i32 as f32);
    let alpha = (c.g(8) as u32 & 255) as f32 / 128.;
    if top >= bottom || left >= right || right - left > w || bottom - top > h || alpha <= 0. {
        return None;
    }
    let rect = [left / w, top / h, (right - left) / w, (bottom - top) / h];
    if !b.trim.contains(&rect) { b.trim.push(rect); }
    if role == "Dialogue" { b.dialogue.push(rect); }
    b.hud.gauges.push(Gauge::Panel {
        rect,
        opacity: alpha.min(1.),
    });
    Some(())
}
// 07 422228 writes mode, fraction and colours, 4222d0 paints the
// surround even when the subsequent segment loop has no non-empty fill.
fn meter(c: &Cpu, b: &mut Batch, lv: u32, ra: u32) -> Option<()> {
    let r = &c.mem.ram;
    let &(_, _, base, len, hash, _) = super::frames::FRAMES
        .iter()
        .find(|s| s.0 == lv && s.1 == "Meter")?;
    if !matches!(ra.wrapping_sub(base), 0x15c | 0x25c)
        || ee_oracle::rec::hash(&c.mem, base, base + len) != hash
    {
        return None;
    }
    let gp = c.g(28) as u32;
    let at = |delta| Some(gp.wrapping_add_signed(rd(r, base + delta)? as i16 as i32));
    let mode = rd(r, at(0xd0)?)?;
    let value = float(r, at(0x360)?)?;
    if mode > 3 || (mode == 3) != (ra == base + 0x15c) || !(0.0..=1.).contains(&value) {
        return None;
    }
    let hi = rd(r, base + 0x32c)?;
    let lo = rd(r, base + 0x330)?;
    let k = float(r, (hi << 16).wrapping_add_signed(lo as i16 as i32))?;
    if !(0.5..=2.).contains(&k) {
        return None;
    }
    let [w, h] = size(r)?;
    let x = f32::from_bits(c.f[12]);
    let y = f32::from_bits(c.f[13]);
    if !x.is_finite() || !y.is_finite() || !(0.0..=w).contains(&x) || !(0.0..=h).contains(&y) {
        return None;
    }
    let a = ink(c.g(5) as u32).a as f32 / 255.;
    // An empty one is a bare dark box.
    if value <= 0. { return Some(()); }
    // Both 10/11 shells span the same 157 design rows. Let each fill
    // retain the independent palette, direction and rounding of its mode.
    b.hud.gauges.push(Gauge::Panel {
        rect: [(x - 10.) / w, (y - 82. * k) / h, 20. / w, 164. * k / h],
        opacity: a,
    });
    if rac_engine::draw_gate::diagnostic() {
        eprintln!(
            "ui-meter field={} mode={mode} fraction={value} scale={k}",
            b.pic
        );
    }
    Some(())
}
fn gauge(c: &Cpu, b: &mut Batch, wheel: bool) -> Option<()> {
    // 07 407138..4071e4: a0/a1 are Y endpoints, a2/a3 are X endpoints.
    let [w, h] = size(&c.mem.ram)?;
    let [y0, y1, x0, x1] = [4, 5, 6, 7].map(|i| c.g(i) as i32 as f32);
    let col = ink(c.g(8) as u32);
    if col.a == 0 || x0 < 0. || (!wheel && x1 > w) || y0.min(y1) < 0. || y0.max(y1) > h {
        return None;
    }
    if wheel {
        // Current tier XP over (next threshold - previous threshold).
        // 41e90c, 41e920: converted once, to a 92-unit span.
        if x1 < x0 || x0 > w || c.g(18) as u32 > 255 {
            return None;
        }
        // The level-up route submits 79..1092. Keep the overflow out of
        // neighbouring wedges. Only the matching selected item consumes it.
        b.wheel = Some((
            c.g(18) as u32,
            ((x1 - x0) / 92.).clamp(0., 1.),
            col.a as f32 / 255.,
        ));
    } else {
        if x1 - x0 != 12. || (y1 - y0).abs() > 64. {
            return None;
        }
        b.hud.gauges.push(Gauge::Segment {
            rect: [x0 / w, y0.min(y1) / h, (x1 - x0) / w, (y1 - y0).abs() / h],
            ink: col,
        });
    }
    if rac_engine::draw_gate::diagnostic() {
        eprintln!(
            "ui-gauge field={} ra={:x} wheel={wheel} rect={x0},{y0},{x1},{y1} colour={col:?}",
            b.pic,
            c.g(31)
        );
    }

    Some(())
}

pub(super) fn capture(c: &Cpu, pic: u64, kind: &str, lv: u32) -> Option<bool> {
    let r = &c.mem.ram;
    let &(_, paint, table, contact, nav, wheel, _, _, segments) =
        bound::BIND.iter().find(|row| row.0 == lv)?;
    let ra = c.g(31) as u32;
    if ra == 0 {
        return None;
    }
    with(pic, |b| match kind {
        "group" if c.pc == paint => {
            let id = widgets::group(b, r, paint, c.g(4) as u32, table, c.g(28) as u32);
            let read = id != Some(0x30000) && crate::native_hud::observe_ui(c);
            if let Some(id) = id {
                super::late::children(b,r,c.g(4) as u32,id,read);
            }
            Some(false)
        }
        "rotation" => {
            super::results::rotation(c,b)?;
            Some(true)
        }
        "Notice" | "Dialogue" | "Panel" => {
            frame(c, b, kind)?;
            Some(true)
        }
        "sprite" => {
            meter(c, b, lv, ra)?;
            Some(true)
        }
        "flat" if ra == contact || ra == nav => {
            blip(c, b, ra == nav)?;
            Some(true)
        }
        "quad" if ra == wheel || segments.contains(&ra) => {
            gauge(c, b, ra == wheel)?;
            Some(true)
        }
        "caption" | "heading" | "terrain" | "player" | "mission" | "tile" | "icon-alt" => {
            local_area::capture(c, b, kind, table)?;
            Some(kind != "terrain")
        }
        _ => None,
    })?
}
pub(crate) fn wheel_item(pic: u64) -> Option<u32> {
    with(pic, |b| b.wheel.map(|(item, _, _)| item)).flatten()
}
pub(crate) fn wheel(out: &mut Vec<rac_engine::ui::prim::Prim>, pic: u64, item: u32) {
    if let Some(Some((key, value, opacity))) = with(pic, |b| b.wheel) {
        if key == item {
            // The way to the next level is the mod's, as on the weapon card and the page.
            let own = crate::arsenal::record(item).and_then(|(f, _)| rac_engine::omni::hud_items::get(f.base.into()));
            rac_engine::ui::instruments::wheel(out, own.map_or(value, |o| o.share), opacity);
        }
    }
}
/// An upright meter whose steps are all empty is a bare dark box (the cannon scene): it is not drawn.
fn bare_meters(b: &mut Batch, [w, h]: [f32; 2]) {
    let full: Vec<[f32; 4]> = b.hud.gauges.iter().filter_map(|g| match g {
        Gauge::Segment { rect, .. } if rect[3] * h >= 1. => Some(*rect),
        _ => None,
    }).collect();
    b.hud.gauges.retain(|g| match g {
        Gauge::Panel { rect: [x, y, dx, dy], .. } if dy * h > 3. * dx * w =>
            full.iter().any(|s| s[0] + s[2] > *x && s[0] < x + dx && s[1] + s[3] > *y && s[1] < y + dy),
        _ => true,
    });
}
/// Boxes that hold nothing but text become pop-ups (`text.rs` paints them): their own plate and the speaker's picture leave the lists.
/// The game's radio and hint box always does, so it is never seen without its text.
fn claim_boxes(b: &mut Batch) {
    if std::mem::replace(&mut b.fitted, true) { return }
    let near = |r: &[f32; 4], q: &[f32; 4]| r.iter().zip(q).all(|(a, b)| (a - b).abs() < 0.04);
    let inside = |[x, y, w, h]: [f32; 4], [l, t, dx, dy]: [f32; 4]| x >= l - 0.01 && x + w <= l + dx + 0.01 && y >= t - 0.02 && y + h <= t + dy + 0.02;
    for rect in b.trim.clone() {
        let talk = b.dialogue.iter().any(|r| near(r, &rect));
        let face = b.front.iter().position(|a| matches!(a, Accent::Portrait { rect: r, .. } if inside(*r, rect)));
        let [x, y, w, h] = rect;
        let art = b.boards.len() + b.accents.len() + b.cues.len() > 0 || face.is_some()
            || b.hud.symbols.iter().any(|m| inside([m.rect[0], m.rect[1], 0., 0.], rect));
        let plain = !art && w < 0.9 && h < 0.45 && (x + w * 0.5 - 0.5).abs() < 0.08 && super::text::fills(b.pic, rect);
        if !talk && !plain || b.boxes.iter().any(|v| near(&v.rect, &rect)) { continue }
        b.hud.gauges.retain(|g| match g {
            Gauge::Panel { rect: r, .. } => !near(r, &rect),
            _ => true,
        });
        let face = face.filter(|_| talk).and_then(|i| match b.front.remove(i) { Accent::Portrait { id, .. } => Some(id), _ => None });
        b.boxes.push(TextBox { rect, face, talk, foot: y + h * 0.5 > 0.5 });
    }
}
pub(super) fn draw(g: &mut Gpu, pic: u64) {
    // The full-screen dim belongs to the displayed GS buffer (one swap
    // after its EE call), independently of the current menu/HUD batch.
    let damage=pic.checked_sub(1).and_then(|k|with(k,|b|b.damage)).flatten();
    with(pic, |b| {
        if b.map.terrain.is_some() {
            return;
        }
        let mut scene = g.ui_gpu.scene().unwrap_or_default().to_vec();
        let before = scene.len();
        let (w,h) = (g.config.width, g.config.height);
        claim_boxes(b);
        if b.boxes.iter().any(|v| v.face.is_some()) { b.images.publish(); }
        bare_meters(b, [w as f32, h as f32]);
        if let Some(alpha) = damage {
            rac_engine::overlay::rect(&mut g.hud, [0.,0.,w as f32,h as f32], [170./255.,0.,0.,alpha]);
        }
        // The count's own plate takes the place of the round one.
        if b.counter.is_some() { b.accents.retain(|a| !matches!(a, Accent::Socket { .. })); }
        accents::paint(&mut scene,w,h,&b.boards);
        accents::paint(&mut scene,w,h,&b.accents);
        b.hud.paint(&mut scene, w, h);
        let opts = crate::hud_layout::Opts::of(&crate::options::get());
        let live = b.hud.live(opts.corners, opts.scale, crate::l10n::word(&["BOSS", "BOSS", "BOSS", "JEFE", "BOSS"]));
        if !live.is_empty() {
            if live.tally.is_some() || live.rails.iter().any(|r| r.portrait.is_some()) { b.images.publish(); }
            g.ui_gpu.set_world_live(live);
        }
        accents::paint(&mut scene,w,h,&b.front);
        accents::prompts(&mut scene,w,h,&b.cues);
        if scene.len() != before {
            b.images.publish();
            g.ui_gpu.set_scene(scene);
        }
    });
}
