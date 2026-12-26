//! SCES-52456. The renderer never rereads game RAM. No prior picture,
//! elapsed-time guess, input generation or change to the guest's routing.
mod notices;
mod awards;
pub(crate) mod signal;
mod sites;
mod tips;
mod tiers;
mod coordinates;
mod c09;
mod c09_sites;
mod c09_arena;
pub(crate) use c09_arena::nested;
pub(crate) fn consume(c:&Cpu)->bool { let result=c09_arena::consume(c) || tips::consume(c);
    if rac_engine::draw_gate::diagnostic() {
        let ra=c.g(31) as u32;
        if result || ra==0x41c484 || matches!(ra,0x3307a4|0x3c21b4|0x495940) {
            let r=&c.mem.ram;
            eprintln!("pass38 layout={:x} ra={ra:x} taken={result} index={:?} ptr={:x} s2={:x} state={:x} a3={:x} phase={:?}",
             c.pc,rd(r,0x2e7c10),c.g(6) as u32,c.g(18) as u32,c.g(17) as u32,c.g(7) as u32,read(r));
        }
    }
    result }
// All 34 overlays, including the seven with no independent HUD message reader.
pub(crate) fn queue_paint(level: u32) -> Option<u32> {
    tiers::SITES.iter().find(|site| site.level == level).map(|site| site.paint.0)
}
pub(crate) fn message_heap(level: u32) -> Option<u32> {
    tiers::SITES.iter().find(|site| site.level == level).map(|site| site.heap)
}

pub(crate) fn register(rows: &mut Vec<rac_engine::draw_gate::Row>) {
    tips::register(rows);
    notices::register(rows);
    tiers::register(rows);
    signal::register(rows);
    c09_arena::register(rows);
}
use crate::pause_root::rd;
use ee_oracle::cpu::Cpu;
use rac_engine::{
    ui::{
        self,
        orbit::passage::{self, Phase, Piece},
    },
    viewer::Gpu,
};
use std::{
    sync::LazyLock,
    sync::{Arc, Mutex},
};

#[derive(Clone, Copy)]
struct Span(u32, u32, u64);
impl Span {
    fn valid(self, c: &Cpu) -> bool {
        let Self(a, n, h) = self;
        (a + n) as usize <= c.mem.ram.len() && ee_oracle::rec::hash(&c.mem, a, a + n) == h
    }
}
struct Site {
    level: u32,
    state: u32,
    draw: u32,
    panel: Span,
    trim: Span,
    layout: Span,
    caller: Span,
}

const LEVEL: u32 = 0x1d545c;
const LOADER: u32 = 0x1d4b48;
const HOLD: u32 = 0x1d4b4c;
use crate::addrs::exit_flag; // [b159 P11c-1] not one address: it moves on five planets
const HP: u32 = 0x1a7430;
const MAX_HP: u32 = 0x142668;

pub(crate) fn bank(ram: &[u8]) -> Option<(u32, u32)> {
    crate::pause_root::draw::active_bank(ram).or_else(|| {
        let level = rd(ram, LEVEL)?;
        let s = sites::SITES.iter().find(|s| s.level == level)?;
        crate::menu_sites::bank_for_get(ram, s.draw - 0x1364)
    })
}

fn caption(ram: &[u8]) -> Option<String> {
    let (ptr, n) = bank(ram)?;
    let table = ram.get(ptr as usize..(ptr + 16 * n) as usize)?;
    let row = table
        .chunks_exact(16)
        .find(|r| r[4..8] == 0x1a5au32.to_le_bytes())?;
    let p = u32::from_le_bytes(row[..4].try_into().ok()?) as usize;
    if p < 0x100000 {
        return None;
    }
    let bytes = ram.get(p..)?;
    let end = bytes.iter().take(128).position(|&b| b == 0)?;
    crate::orbit_notices::decode(&bytes[..end], false)
}

// [C] ls_timer and p4b. HOLD plus phase 2 is the sustained flight.
// Exit alone can precede a level change or outlive the flight.
// [I] Zero health during play is a death candidate, never a button or
// evidence that a checkpoint caption or a continue prompt was drawn.
fn phase(level: u32, state: u32, hold: u32, exit: u32, hp: u32, max: u32) -> Option<Phase> {
    crate::planets::get(level)?;
    match (state, hold, exit) {
        (2, 1, 1) => Some(Phase::Transit(2)),
        (0..=4, 0..=1, 0..=1) => Some(Phase::Load(state as u8)),
        (5, 0, 0) if hp == 0 && (1..=999).contains(&max) && level < 30 => Some(Phase::Return),
        _ => None,
    }
}
fn read(ram: &[u8]) -> Option<Phase> {
    phase(
        rd(ram, LEVEL)?,
        rd(ram, LOADER)?,
        rd(ram, HOLD)?,
        exit_flag(ram)?, // [b159 P11c-1]
        rd(ram, HP)?,
        rd(ram, MAX_HP)?,
    )
}

#[derive(Clone)]
enum Art {
    Signal(signal::Card),
    Passage(Phase, Arc<str>),
    Help(Arc<[Piece]>, Option<(f32, f32)>),
    Saving(String, Option<(Option<String>, String)>),
    Award(String),
    Dispatch(ui::orbit::c09_pages::Card),
    Skin,
}
struct Entry {
    field: u64,
    art: Art,
}
const COUNT: usize = 64;
static PICTURES: Mutex<[Option<Entry>; COUNT]> = Mutex::new([const { None }; COUNT]);

#[derive(Default)]
struct Step {
    field: Option<u64>,
    tip: Option<tips::Claim>,
    notice: Option<Art>,
    arena: Option<c09_arena::Deal>,
    skin: bool,
}
// begin/finish run on the producer. The EE worker owns the intervening calls.
struct Transfer;
static STEP: Transfer = Transfer;
impl Transfer {
    fn with_borrow_mut<T>(&self, f: impl FnOnce(&mut Step)->T) -> T {
        static LIVE: LazyLock<Mutex<Step>> = LazyLock::new(Default::default);
        f(&mut LIVE.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

pub(crate) fn dialog(ram: &[u8]) -> Option<u32> {
    rd(ram, crate::pause_root::draw::dialog_flag(ram)?)
}

pub(crate) fn eligible() -> bool {
    crate::orbit::enabled()
        && crate::pause_root::draw::enabled()
        && !ui::gpu::refused()
        && !ui::is_open()
        && !rac_engine::achievements::is_open()
        && !crate::omni_pc::modal()
        && !crate::orbit::wheel_active()
        && !crate::upgrade::orbit_busy()
}

/// Immediately before m.frame(). Field k will enqueue picture k+1.
pub(crate) fn begin(field: u64) {
    if crate::pause_root::draw::enabled() { signal::begin_shop(field); crate::orbit::begin_wheel(field); }
    STEP.with_borrow_mut(|s| {
        *s = Step {
            field: eligible().then_some(field),
            tip: None,
            notice: None,
            arena: None,
            skin: false,
        }
    });
}

/// After field += 1, before queueing this picture. Never use an adjacent
/// field or keep a timer alive after the predicate ends.
pub(crate) fn finish(ram: &[u8], field: u64) {
    if crate::pause_root::draw::enabled() {
        crate::p2k_box::orbit_continue::finish(ram, field);
    }
    let step = STEP.with_borrow_mut(std::mem::take);
    if rac_engine::draw_gate::diagnostic() {
        eprintln!("pass38 finish={field} begin={:?} phase={:?} tip={} pending={} skin={} notice={}",
            step.field,read(ram),step.tip.is_some(),step.arena.is_some(),step.skin,step.notice.is_some());
    }
    let art = if step.field.and_then(|k| k.checked_add(1)) != Some(field) {
        None
    } else if let Some(tip) = step.tip {
        if tip.done {
            if tip.edge.is_some() {
                Some(Art::Help(tip.parts, tip.edge))
            } else {
                Some(tip.dispatch.map(Art::Dispatch).unwrap_or_else(|| Art::Help(tip.parts, None)))
            }
        } else {
            eprintln!("orbit: incomplete tip transfer field={field}");
            None
        }
    } else if step.arena.is_some() {
        eprintln!("orbit: incomplete result transfer field={field}");
        None
    } else if step.skin && step.notice.is_none() {
        Some(Art::Skin)
    } else if step.notice.is_some() {
        step.notice
    } else if eligible() && !crate::pause_root::paused() && dialog(ram) != Some(1) {
        if signal::monitor(ram) {
            Some(Art::Signal(signal::Card::Monitor))
        } else { read(ram).map(|p| {
            let label = if p == Phase::Return {
                String::new()
            } else {
                // PAL T 1a5a is copy only. Loading works through a bank swap.
                caption(ram).unwrap_or_else(|| crate::l10n::word(&[
                    "LOADING", "CHARGEMENT", "L\u{c4}DT", "CARGANDO", "CARICAMENTO",
                ]))
            };
            Art::Passage(p, label.into())
        }) }
    } else {
        None
    };
    let mut ring = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    if rac_engine::serve::first(field) <= 1 {
        ring.fill_with(|| None);
    }
    ring[field as usize % COUNT] = art.map(|art| Entry { field, art });
}

// Only bridge consecutive non-world submissions.
// An actual flight shot, movie or a new page takes precedence.
static EXIT_GAP: Mutex<[u64; COUNT]> = Mutex::new([0; COUNT]);
static GAP: Mutex<[u64; COUNT]> = Mutex::new([0; COUNT]);
static FRONT_EXIT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(crate) fn leaving_slots(pic: u64) {
    FRONT_EXIT.store(pic, std::sync::atomic::Ordering::Release);
}
pub(crate) fn travel(field: u64, world: bool) {
    if !crate::retail_ui::locked(field) { return; }
    let prev = field.saturating_sub(1);
    // The host can present one final chart after the EE pops the picker.
    // The non-world gap then starts two stamps after its last data, with
    // a live camera on the intervening stamp. Never bridge into Missions.
    let chart = crate::battle_menu::snapshot::chart(prev)
        || (crate::battle_menu::snapshot::chart(prev.saturating_sub(1))
            && !crate::battle_menu::snapshot::from_chart(prev));
    let card = loading(field);
    let mut exits = EXIT_GAP.lock().unwrap_or_else(|e|e.into_inner());
    if rac_engine::serve::first(field)<=1 {exits.fill(0);}
    let exit = !world && prev>0 && !crate::battle_menu::snapshot::from_chart(field)
        && !crate::battle_menu::snapshot::chart(field)
        && (chart || exits[prev as usize % COUNT]==prev);
    exits[field as usize % COUNT]=if exit && !card {field} else {0};
    drop(exits);
    let front = !world && FRONT_EXIT.load(std::sync::atomic::Ordering::Acquire) == field;
    let mut ring = GAP.lock().unwrap_or_else(|e| e.into_inner());
    if rac_engine::serve::first(field) <= 1 { ring.fill(0); }
    let bridge = !world && prev > 0 && (front || (!crate::modern2_title::picture(field)
        && (chart || ring[prev as usize % COUNT] == prev)));
    ring[field as usize % COUNT] = if card || bridge { field } else { 0 };
}

pub(crate) fn bridge(g: &mut Gpu, field: u64, movie: bool) {
    if !movie && field>0 && crate::retail_ui::locked(field) && !ui::is_open()
        && !crate::omni_pc::modal() && !rac_engine::achievements::is_open()
        && EXIT_GAP.lock().unwrap_or_else(|e|e.into_inner())[field as usize % COUNT]==field {
        // The retiring cockpit can still contain a restore plane and an achievement.
        // Own the entire target even when generic HUD or a toast was queued.
        let (w,h)=(g.config.width as f32,g.config.height as f32);
        g.hud.clear();
        g.ui_gpu.clear_world_hud();
        g.ui_gpu.orbit.close();
        rac_engine::overlay::rect(&mut g.hud,[0.,0.,w,h],[0.,0.,0.,1.]);
        crate::pc_save::loading(g, field);
        return;
    }
    if movie || !crate::retail_ui::locked(field) || ui::is_open()
        || crate::omni_pc::modal() || rac_engine::achievements::is_open()
        || g.ui_gpu.orbit.scheduled() || crate::battle_menu::snapshot::chart(field)
        || crate::battle_menu::snapshot::from_chart(field)
        || GAP.lock().unwrap_or_else(|e| e.into_inner())[field as usize % COUNT] != field {
        return;
    }
    if !loading(field) && (queued(field) || crate::retail_ui::play_panels(field)
        || crate::retail_ui::pages::question(field)) { return; }
    // Clear the whole target including overscan, after generic text and HUD.
    let (w,h) = (g.config.width as f32, g.config.height as f32);
    g.hud.clear();
    rac_engine::overlay::rect(&mut g.hud, [0.,0.,w,h], [0.,0.,0.,1.]);
    g.ui_gpu.clear_world_hud();
    let label = crate::l10n::word(&["LOADING","CHARGEMENT","L\u{c4}DT","CARGANDO","CARICAMENTO"]);
    g.ui_gpu.set_scene(passage::transition(Phase::Transit(2),field,&label));
}

pub(crate) fn loading(field: u64) -> bool {
    PICTURES.lock().unwrap_or_else(|e| e.into_inner())[field as usize % COUNT]
        .as_ref().is_some_and(|e| e.field == field && matches!(&e.art, Art::Passage(Phase::Load(_) | Phase::Transit(_), _)))
}

/// [062 TRAVEL] The loading page covers the whole picture of this field, also where the game itself draws no card any more (`bridge`, the same
/// conditions): the game's own part of a travel after its card, 100 to 400 fields (load_pace.rs).
pub(crate) fn covered(field: u64) -> bool {
    crate::retail_ui::locked(field) && GAP.lock().unwrap_or_else(|e| e.into_inner())[field as usize % COUNT] == field
        && !ui::is_open() && !crate::omni_pc::modal() && !rac_engine::achievements::is_open()
        && !crate::battle_menu::snapshot::chart(field) && !crate::battle_menu::snapshot::from_chart(field)
        && (loading(field) || !(queued(field) || crate::retail_ui::play_panels(field) || crate::retail_ui::pages::question(field)))
}

/// [P88 LOADING] Which loading page this field shows (load_pace.rs).
pub(crate) fn loading_phase(field: u64) -> Option<Phase> {
    PICTURES.lock().unwrap_or_else(|e| e.into_inner())[field as usize % COUNT].as_ref().filter(|e| e.field == field)
        .and_then(|e| match &e.art { Art::Passage(p @ (Phase::Load(_) | Phase::Transit(_)), _) => Some(*p), _ => None })
}

pub(crate) fn saving(field: u64) -> bool {
    PICTURES.lock().unwrap_or_else(|e| e.into_inner())[field as usize % COUNT]
        .as_ref().is_some_and(|e| e.field == field && matches!(&e.art, Art::Saving(..)))
}

pub(crate) fn queued(field: u64) -> bool {
    PICTURES.lock().unwrap_or_else(|e| e.into_inner())[field as usize % COUNT]
        .as_ref().is_some_and(|e| e.field == field)
}

pub(crate) fn draw(g: &mut Gpu, field: u64, movie: bool, held: bool) -> bool {
    if movie
        || held
        || !eligible()
        || crate::host::owner::current().captures_pointer()
        || g.ui_gpu.orbit.scheduled() || g.ui_gpu.scene().is_some_and(|s| !s.is_empty()) {
        if rac_engine::draw_gate::diagnostic() && queued(field) {
            eprintln!("pass38 veto={field} movie={movie} held={held} eligible={} pointer={} scheduled={} scene={}",
                eligible(), crate::host::owner::current().captures_pointer(),g.ui_gpu.orbit.scheduled(),g.ui_gpu.scene().is_some_and(|s|!s.is_empty()));
        }
        return false;
    }
    let art = PICTURES.lock().unwrap_or_else(|e| e.into_inner())[field as usize % COUNT]
        .as_ref()
        .filter(|e| e.field == field)
        .map(|e| e.art.clone());
    if rac_engine::draw_gate::diagnostic() && art.is_some() {eprintln!("pass38 present={field}");}
    match art {
        Some(Art::Signal(card)) => g.ui_gpu.set_scene(signal::paint(&card)),
        Some(Art::Passage(p, label)) => {
            if crate::retail_ui::locked(field) && matches!(p, Phase::Load(_) | Phase::Transit(_)) {
                // Full target, including the bars outside the design canvas.
                // The central Transit card also says LOADING. Leave Return alone.
                let (w, h) = (g.config.width, g.config.height);
                g.hud.clear();
                rac_engine::overlay::rect(&mut g.hud, [0., 0., w as f32, h as f32], [0., 0., 0., 1.]);
                g.ui_gpu.clear_world_hud();
            }
            g.ui_gpu.set_scene(passage::transition(p, field, &label));
        }
        Some(Art::Skin) => {
            let mut v=Vec::new();
            ui::orbit::c09_pages::edges(&mut v,ui::prim::Rect::new(14.,106.,1252.,486.),true);
            g.ui_gpu.set_scene(v);
        }
        Some(Art::Dispatch(card)) => g.ui_gpu.set_scene(ui::orbit::c09_pages::draw(&card, crate::host_screens::look().glyphs)),
        Some(Art::Help(parts, edge)) => {
            let panel = passage::help(&parts, crate::host_screens::look().glyphs, edge, g.config.width, g.config.height);
            if !panel.is_empty() { g.ui_gpu.set_scene(panel); }
        }
        Some(Art::Award(text)) => { let v = passage::award(&text, g.config.width, g.config.height); g.ui_gpu.set_scene(v) },
        Some(Art::Saving(body, hint)) => g.ui_gpu.set_scene(passage::saving(
            &body,
            hint.as_ref().map(|(key, text)| (key.as_deref(), text.as_str())),
            crate::host_screens::look().glyphs.glyph(crate::kbm_prompts::physical_symbol(
                rac_engine::ui::prim::Symbol::Cross,
            )),
            g.config.width,
            g.config.height,
        )),
        None => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loader_boundaries() {
        assert_eq!(phase(2, 5, 0, 1, 10, 10), None);
        assert_eq!(phase(2, 0, 1, 1, 10, 10), Some(Phase::Load(0)));
        assert_eq!(phase(2, 2, 1, 1, 10, 10), Some(Phase::Transit(2)));
        assert_eq!(phase(2, 2, 0, 1, 10, 10), Some(Phase::Load(2)));
        assert_eq!(phase(2, 5, 0, 0, 10, 10), None);
        assert_eq!(phase(u32::MAX, 0, 0, 0, 0, 0), None);
        assert_eq!(phase(1, 5, 0, 0, 0, 10), Some(Phase::Return));
        assert_eq!(phase(1, 5, 0, 0, 0, 0), None);
        assert_eq!(phase(1, 5, 0, 7, 0, 10), None);
    }
}
