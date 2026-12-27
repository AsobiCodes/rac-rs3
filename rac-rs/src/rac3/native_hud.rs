//! PAL retained UI. All paint suppression is opt-in and per invocation.
//! See our notes for the game-thread caller contract.
use crate::{hud_layout::Opts, modern2_style::Style};
use rac_engine::ui::{self, hud::Frame};
use std::sync::Mutex;

// Machine::frame resumes the EE on a different thread. The producer owns
// begin/drain and the EE owns paint. No guard is held across frame().
fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[path = "native_hud_values.rs"]
mod values;
#[path="hud_sites.rs"]
pub mod sites;
#[path="hud_review.rs"]
pub mod review;

static ENTRY: Mutex<[(u64,u8);6]> = Mutex::new([(0,0);6]);
static CURRENT: Mutex<Option<(u64, Frame)>> = Mutex::new(None);

// The strict hand never calls the old job-dependent skip gate. Remember
// addresses of successfully decoded groups, not their rendered panels.
#[derive(Clone, Copy, Default)]
struct GroupSource {
    field: u64,
    level: u32,
    paint: u32,
    group: u32,
    gp: u32,
}
static SOURCES: Mutex<[GroupSource; 6]> = Mutex::new([GroupSource {
    field: 0, level: 0, paint: 0, group: 0, gp: 0,
}; 6]);

/// The first pause push stops group traversal before its page is populated.
/// Re-read only the preceding live set, even if the parent is now hidden.
/// This is additive and cannot authorize a skip or change a widget.
pub(crate) fn entry_hud(ram: &[u8], field: u64) {
    if !crate::retail_ui::locked(field) || rac_engine::serve::first(field) <= 1 || ui::gpu::refused()
        || ui::is_open() || crate::debug_keys::hidden() || crate::omni_pc::modal() {
        return;
    }
    let Some(level) = crate::pause_root::rd(ram, crate::addrs::CUR_LEVEL) else { return };
    let mut slot = locked(&CURRENT);
    let sources = *locked(&SOURCES);
    let last = sources.iter().map(|s| s.field).max().unwrap_or(0);
    if last == 0 || !matches!(field.checked_sub(last), Some(1..=4)) { return; }
    let entering = crate::pause_root::owned_picture(field) || crate::pause_root::paused()
        || crate::modern_open::page_pad().0 & 0x800 != 0
        || crate::pause_root::draw::opening_root(ram);
    // The first missing traversal can precede even the root's active bit.
    let health_tail = !entering && field == last + 1 && sources[1].field == last
        && sources[1].gp.checked_sub(0x48d0)
            .and_then(|a| crate::pause_root::rd(ram,a)) == Some(0);
    if !entering && (field != last + 1 || (slot.is_none() && !health_tail)) { return; }
    let mut fresh = [const { None }; 6];
    for (i, src) in sources.iter().enumerate().filter(|(_, s)| s.field == last) {
        if health_tail && i != 1 && slot.is_none() { continue; }
        if src.level != level || ram.get(src.paint as usize..src.paint as usize + GROUP.len())
            != Some(GROUP.as_slice()) { return; }
        let Some((index, p)) = values::read_group(ram, src.paint, src.group, src.gp, field, true)
            else { return };
        if index != i || p.alpha <= 0. { return; }
        fresh[i] = Some(p);
    }
    let opts = Opts::of(&crate::options::get());
    let (id, frame) = slot.get_or_insert_with(|| (field, Frame {
        request: [None;3], corners: opts.corners, scale: opts.scale, panels: Default::default(),
    }));
    if *id != field { return; }
    if let Some(weapon) = &fresh[0] { frame.request = weapon.models; }
    for (dst, src) in frame.panels.iter_mut().zip(fresh) {
        if dst.is_none() { *dst = src; }
    }
    if rac_engine::draw_gate::diagnostic() { eprintln!("ui-entry field={field} groups={last}"); }
}


/// M: register each as a 0xe4-byte void hand with caller RA = entry - 0x778.
/// Generated PAL rec Fn bounds and full hashes, checked against the common
/// prologue. Single-player overlays only. Registration is intentionally external.
pub const PAINT: &[(u32,u64)] = &[
    (0x51dd38, 0x2b69bb9cb7dcb07b), // 01
    (0x4ee370, 0xdf7809ec09bb72b7), // 02
    (0x50b788, 0xd438c865b0635453), // 03
    (0x5285b0, 0x155d358a1c5dd017), // 04
    (0x517188, 0x8d1d53821a00453), // 05
    (0x501450, 0x97e5f5add79e7847), // 06
    (0x51ca40, 0x3994a2944078aca7), // 07
    (0x4f8080, 0x66dc0ef50909c467), // 08
    (0x530e28, 0x7a814a38efb40103), // 09
    (0x500f30, 0x4ef1a1b8e63332d7), // 10
    (0x4f3e68, 0x59fd41a09eeb5803), // 11
    (0x51f480, 0x1f05869852578267), // 12
    (0x4fdc88, 0x46da95406e77dbd3), // 13
    (0x5086c0, 0x2239cacf05110c27), // 14
    (0x52f4c8, 0x4b291abc37187b33), // 16
    (0x4f6da0, 0x54a67364afb3c137), // 17
    (0x530b18, 0x76fb8c45529b761b), // 18
    (0x50f850, 0xe6a33bd02c826c47), // 19
    (0x53dd80, 0xbcbcfda47a23c567), // 20
    (0x4f4b20, 0x65b42a7bc0edeeb7), // 21
    (0x524a50, 0x3ea14323025ac147), // 22
    (0x501ae8, 0x1da2b5dc7a07e583), // 23
    (0x502b70, 0xda2be02df959f6b7), // 24
    (0x526cd0, 0xe32ea6208f910207), // 26
    (0x4ec580, 0x5d2abfc6fc590d67), // 27
    (0x4e5a20, 0xe2115b9d9b490537), // 28
    (0x529488, 0x9d68191be6c7b3d3), // 29
];

const GROUP: [u8;32] = [
    0xd0,0xff,0xbd,0x27,0x01,0x00,0x07,0x24,0x18,0x00,0xb1,0xff,0x2d,0x30,0xa0,0x03,
    0x20,0x00,0xb2,0xff,0x2d,0x88,0x80,0x00,0x10,0x00,0xb0,0xff,0x28,0x00,0xbf,0xff,
];

fn allowed() -> bool {
    !ui::gpu::refused() && !ui::is_open() && !crate::debug_keys::hidden()
        && !crate::menu_keys::paused() && !crate::pause_root::paused()
}

fn can_sample(field: u64) -> bool {
    allowed() || (crate::retail_ui::locked(field) && !ui::gpu::refused()
        && !ui::is_open() && !crate::debug_keys::hidden())
}

/// The caller must guarantee a single native world with the HUD pass available.
pub fn begin(field: u64, eligible: bool) {
    if rac_engine::serve::first(field) <= 1 {
        *locked(&SOURCES) = Default::default();
    }
    {
        let mut slot = locked(&CURRENT);
        *slot = None;
        if (!eligible && !crate::retail_ui::active()) || !can_sample(field) || !crate::modern2_style::orbit()
            || crate::modern2_style::style()!=Style::Modern3 {
            *locked(&ENTRY) = [(0,0);6];
            values::reset();
            return;
        }
        let opts = Opts::of(&crate::options::get());
        *slot = Some((field, Frame { request:[None;3], corners:opts.corners, scale:opts.scale, panels:Default::default() }));
    }
}

/// Only at the group paint entry. True means its complete replacement was queued.
/// Never short-circuit widget creation, state changes or the shared visibility dispatcher.
pub fn replace(ram: &[u8], pc: u32, a0: u32, gp: u32) -> bool {
    {
        let mut slot = locked(&CURRENT);
        let Some((field, scene)) = slot.as_mut() else { if rac_engine::draw_gate::diagnostic(){eprintln!("gate38 no frame");} return false };
        if !can_sample(*field) || !(0x300000..0x600000).contains(&pc) {return false;}
        if ram.get(pc as usize..pc as usize+32) != Some(GROUP.as_slice()) {
            // Additional hands must also pass the full rec hash and caller gate.
            let value=values::extras::message(ram,pc,a0)
                .or_else(||values::extras::boss(ram,pc,a0,gp,*field));
            let Some((i,p))=value else {return false;};
            // The same verified leaf may repaint the same slot in one field.
            // Keep the last complete value, never a PAL copy under the first.
            if i==10 && (p.button.is_some() || p.keycap.is_some()) && p.alpha>0. {
                crate::orbit::interaction(*field);
            }
            scene.panels[i]=Some(p);
            return true;
        }
        let level=ram.get(0x1d545c..0x1d5460).and_then(|b|b.try_into().ok()).map(u32::from_le_bytes);
        if !PAINT.iter().any(|&(a,_)|pc==a) && !sites::COMIC.iter().any(|&(l,a,_)|pc==a && Some(l)==level){return false;}
        review::group(ram,pc,a0,scene);
        let Some((index,mut panel)) = values::read(ram, pc, a0, gp, *field) else { return false };
        if index>=6 {
            // The level-26 number is proved, its enemy identity is not.
            // Keep the original symbol, timer and count together in normal play.
            // Under the lock, keep both PAL numbers without inventing a noun.
            if index==13 && !review::REVIEW && !crate::retail_ui::active() {return false;}
            scene.panels[index]=Some(panel);
            // The radar contact layer needs its original contrast backing.
            // A review probe never takes over the unknown counter artwork.
            return index!=12 && index!=13;
        }
        if crate::retail_ui::locked(*field) && panel.alpha > 0. && let Some(level) = level {
            locked(&SOURCES)[index] = GroupSource { field: *field, level, paint: pc, group: a0, gp };
        }
        if index==0 {
            scene.request = panel.models;
            // Cold models use the same validated weapon names until the atlas publishes.
        }
        if rac_engine::draw_gate::diagnostic() {
            eprintln!("panel38 pic={} slot={index} lines={:?} fill={:?} alpha={} models={:?}",*field,panel.lines,panel.fill,panel.alpha,panel.models);
        }
        let enter = if crate::retail_ui::active() { 1. } else {
            let mut rows = locked(&ENTRY);
            let (last,age) = rows[index];
            let next = match (*field).checked_sub(last) {
                Some(0) if age!=0 => age,
                Some(1) if age!=0 => (age+1).min(6),
                // First frame after enabling and after an atlas miss must be legible.
                _ if age==0 => 6,
                _ => 1,
            };
            rows[index] = (*field,next);
            next as f32/6.
        };
        panel.alpha *= enter;
        for alpha in &mut panel.line_alpha { *alpha *= enter; }
        scene.panels[index] = Some(panel);
        true
    }
}

// PAL message paints target the next display buffer. Stage just the decoded
// values, paired with that submission, including the final fading sample.
// No framebuffer or interpolated alpha is used. A restore may already have
// a fully visible prompt, but must not advance the start of a fade.
type Notices = [Option<ui::hud::Panel>; 5];
static NOTICES: Mutex<Option<(u64, Notices)>> = Mutex::new(None);

pub(crate) fn finish(field: u64) -> Option<Frame> {
    let current = locked(&CURRENT).take();
    let mut pending = locked(&NOTICES);
    let prior = pending.take();
    let (id, mut frame) = current?;
    if field == id && enabled() {
        if crate::retail_ui::locked(field) {
            for p in frame.panels.iter().flatten() {crate::retail_ui::text::panel(field,p);}
            return Some(frame);
        }
        let next: Notices = std::array::from_fn(|i| frame.panels[6+i].take());
        if let Some((_, values)) = prior.filter(|(due,_)| rac_engine::serve::first(field) > 1 && *due == field) {
            for (dst, p) in frame.panels[6..11].iter_mut().zip(values) { *dst = p; }
        } else if rac_engine::serve::first(field) == 1 {
            for (dst, p) in frame.panels[6..11].iter_mut().zip(&next) {
                *dst = p.as_ref().filter(|p| p.alpha == 1.).cloned();
            }
        }
        if rac_engine::draw_gate::diagnostic() {
            for (i,p) in frame.panels[6..11].iter().enumerate() {
                if let Some(p) = p { eprintln!("notice42 field={field} slot={i} alpha={} text={:?}",p.alpha,p.lines[0]); }
            }
        }
        *pending = Some((field.saturating_add(1), next));
    }
    if rac_engine::draw_gate::diagnostic(){eprintln!("panel38 drain={field} id={id} slots={:?}",frame.panels.each_ref().map(Option::is_some));}
    // [UI-H] Sights outlive the corner plates. Carry eligibility on empty fields
    // too, without queuing an empty UI scene or borrowing a previous picture.
    (field == id).then_some(frame)
    // [/UI-H]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_and_wrong_entry_are_passthrough() {
        begin(1,false);
        assert!(!replace(&[],0x51ca40,0x21f000,0x1dc8b0));
        assert!(finish(1).is_none());
        assert_eq!(PAINT.len(),27);
    }
    #[test]
    // [UI-H]
    fn eligible_sight_only_field_is_single_use() {
        let frame = Frame { request:[None;3], corners:true, scale:1., panels:Default::default() };
        *locked(&CURRENT) = Some((11,frame));
        assert!(finish(11).unwrap().panels.iter().all(Option::is_none));
        assert!(finish(11).is_none());
    }
    #[test]
    // [/UI-H]
    fn no_cross_field_replay() {
        let mut frame = Frame { request:[None;3], corners:true, scale:1., panels:Default::default() };
        frame.panels[0] = Some(Default::default());
        *locked(&CURRENT) = Some((5,frame));
        assert!(finish(6).is_none());
        assert!(finish(5).is_none());
    }
}

use crate::{addrs::{Addrs, View}, shared::Shared};
use ee_oracle::{cpu::Cpu, gs::Job};
use std::sync::{Arc, OnceLock, atomic::Ordering, mpsc::Receiver};

pub(crate) fn observe_ui(c:&Cpu) -> bool {
    // Read visible panels without depending on the world-job queue or authorizing a skip.
    let gp=adjusted_gp(c).unwrap_or(c.g(28) as u32);
    replace(&c.mem.ram,c.pc,c.g(4) as u32,gp)
}

pub(crate) fn enabled() -> bool {
    if crate::retail_ui::active() {return true}
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("RAC3_HUD_DRAW_GATE").is_ok_and(|v| v == "1"))
}

// The producer can prove a job exists only inside the actual paint call.
// Save that first job for route(), ahead of all later jobs from this same field.
pub(crate) struct Jobs {
    queue: Mutex<(Receiver<Job>, Option<Job>)>,
    edge: Mutex<Edge>,
}

struct World {
    field: u64,
    jobs: Arc<Jobs>,
    shared: Arc<Shared>,
    camera: Addrs,
    level: u32,
    core: u32,
    pending: bool,
}

// Addresses only. Never carry display values or a picture across fields.
#[derive(Default)]
struct Edge {
    core: u32,
    observed: u64,
    paint: u32,
    expected: u8,
    groups: [(u32, u32); 5],
    resume: u64,
}

impl Edge {
    fn observe(&mut self, w: &World, c: &Cpu, gp: u32) {
        if self.observed != w.field || self.core != w.core {
            if self.core != w.core || self.paint != c.pc { self.expected = 0; }
            self.paint = c.pc;
            self.groups = [(0, 0); 5];
            self.observed = w.field;
            self.core = w.core;
        }
        let a = c.g(4) as u32;
        if let Some(pair) = self.groups.iter_mut().find(|p| p.0 == 0 || p.0 == a) {
            *pair = (a, gp);
        }
    }

    // A ship prompt, a challenge and ordinary play have different live
    // groups. Remember only the membership, never a previous panel value.
    fn mask(panels: &[Option<ui::hud::Panel>]) -> u8 {
        panels.iter().take(4).enumerate().fold(0, |mask, (i, p)|
            mask | (u8::from(p.as_ref().is_some_and(|p| p.alpha > 0.)) << i))
    }
    fn complete(&self, panels: &[Option<ui::hud::Panel>]) -> bool {
        self.expected != 0 && Self::mask(panels) == self.expected
    }

    fn sample(&self, ram: &[u8], w: &World, scene: &mut Frame, push: bool) -> bool {
        if self.core != w.core || self.observed == 0
            || !matches!(w.field.checked_sub(self.observed), Some(0..=2))
            || ram.get(self.paint as usize..self.paint as usize + GROUP.len()) != Some(GROUP.as_slice()) { return false; }
        let mut panels = [const { None }; 4];
        for &(a, gp) in &self.groups {
            if a == 0 { continue; }
            if let Some((i, p)) = values::read_group(ram, self.paint, a, gp, w.field, push)
                && i < panels.len() && p.alpha > 0. { panels[i] = Some(p); }
        }
        if !self.complete(&panels) { return false; }
        if let Some(weapon) = &panels[0] { scene.request = weapon.models; }
        for (dst, p) in scene.panels.iter_mut().zip(panels) { *dst = p; }
        true
    }
}

pub(crate) fn release_world(ram: &[u8], field: u64) -> bool {
    locked(&WORLD).as_ref().is_some_and(|w| w.field == field && !w.pending && w.live(ram))
}

static WORLD: Mutex<Option<World>> = Mutex::new(None);

impl Jobs {
    pub(crate) fn new(rx: Receiver<Job>) -> Arc<Self> {
        Arc::new(Self { queue: Mutex::new((rx, None)), edge: Mutex::default() })
    }

    pub(crate) fn arm(self: &Arc<Self>, field: u64, shared: &Arc<Shared>,
                      camera: Option<(Addrs, u32, u32)>, ram: &[u8]) -> bool {
        let Some((camera, level, core)) = camera else { return false };
        // The menu can pop *inside* m.frame(). Keep a candidate only for
        // this page veto. owned() still requires every live check and a job.
        let pending = crate::pause_root::draw::enabled()
            && !crate::pause_root::draw::world_only(ram);
        let world = World { field, jobs: self.clone(), shared: shared.clone(), camera, level, core, pending };
        if !world.check(ram, pending) { return false; }
        *locked(&WORLD) = Some(world);
        true
    }

    /// The jobs of a field nobody is to see (held_field.rs).
    pub(crate) fn skip(&self) {
        let mut queue = locked(&self.queue);
        queue.1 = None;
        queue.0.try_iter().for_each(drop);
    }

    pub(crate) fn drain(&self, ram: &[u8], overlay: bool, restored: bool,
                        pipe: &rac_engine::gsfull::ovl_pipe::GsPipe) -> (Vec<Job>, bool) {
        let world = if enabled() { locked(&WORLD).take() } else { None };
        let mut queue = locked(&self.queue);
        let jobs: Vec<_> = queue.1.take().into_iter().chain(queue.0.try_iter()).collect();
        drop(queue);
        let opening = world.filter(|_| crate::pause_root::draw::enabled())
            .is_some_and(|w| self.boundary(&w, ram, overlay, restored, jobs.len(), pipe));
        (jobs, opening)
    }

    fn boundary(&self, w: &World, ram: &[u8], overlay: bool, restored: bool,
                jobs: usize, pipe: &rac_engine::gsfull::ovl_pipe::GsPipe) -> bool {
        let mut slot = locked(&CURRENT);
        let Some((field, scene)) = slot.as_mut().filter(|(k, _)| *k == w.field) else { return false };
        let mut edge = locked(&self.edge);
        let close = w.pending && jobs == 1 && edge.observed == *field;
        let follow = edge.resume == *field && edge.core == w.core;
        if close { edge.resume = field.saturating_add(1); }
        let empty = scene.panels[..4].iter().all(Option::is_none);
        let mask = Edge::mask(&scene.panels);
        if !empty && !w.pending && edge.observed == *field {
            edge.expected = mask;
        }
        // The input latch can precede the first wheel callback by one field.
        // Add fresh panels only. Never authorize a paint skip from the latch.
        let wheel_start = empty && !w.pending && edge.observed == *field
            && crate::orbit::wheel_active() && !crate::pause_root::draw::world_only(ram);
        let opening = wheel_start || (empty && !w.pending && matches!(field.checked_sub(edge.observed), Some(1..=2)));
        let restore = restored && rac_engine::serve::first(*field) == 1;
        if !restore && !close && !follow && !opening {
            if w.pending && empty { *slot = None; }
            return false;
        }
        // The second world picture can finish after the root was pushed.
        // Permit an additive sample only, never ownership of a guest paint.
        let push = opening && !wheel_start && jobs > 1
            && field.checked_sub(edge.observed) == Some(2)
            && crate::pause_root::draw::opening_root(ram);
        if !overlay || jobs == 0 || !w.check(ram, wheel_start || push) {
            if w.pending && empty { *slot = None; }
            return false;
        }
        // A no-dispatch opener can still expose the live PAL records.
        // On pop the first job may only arrive after the group calls.
        let sampled = empty && (opening || close) && edge.sample(ram, w, scene, push);
        let complete = edge.complete(&scene.panels);
        if rac_engine::draw_gate::diagnostic() {
            eprintln!("boundary39 field={field} restore={restore} close={close} follow={follow} opening={opening} wheel_start={wheel_start} sampled={sampled} complete={complete}");
        }
        // On a verified one-job pop the last copy can sample the missing pause
        // download. Without a replacement do not publish that plane at all.
        if (close || follow) && !complete { pipe.hold_picture(*field); }
        if complete && !opening && (restore || close || follow) { pipe.replace_boundary_hud(*field); }
        if w.pending && empty && !sampled { *slot = None; }
        opening && !wheel_start && sampled && complete
    }
}

pub(crate) fn same_world(ram:&[u8],field:u64)->bool {
    locked(&WORLD).as_ref().is_some_and(|w|w.field==field && crate::pause_root::rd(ram,crate::addrs::CUR_LEVEL)==Some(w.level)
        && w.camera.valid(ram) && w.camera.core_base(ram)==Some(w.core))
}
impl World {
    fn live(&self, ram: &[u8]) -> bool { self.check(ram, false) }

    fn check(&self, ram: &[u8], pending: bool) -> bool {
        use crate::pause_root::rd;
        let s = &self.shared;
        macro_rules! require_live {
            ($ok:expr) => {
                if !$ok {
                    if rac_engine::draw_gate::diagnostic() {
                        eprintln!("gate37 world veto={}", stringify!($ok));
                    }
                    return false;
                }
            };
        }
        require_live!(s.native_live.load(Ordering::Acquire));
        require_live!(!s.emu.load(Ordering::Relaxed));
        // frozen comes from the previous displayed GS frame. On the first
        // unpaused EE paint use the live PAL page and modal checks below.
        require_live!(!s.frozen.load(Ordering::Relaxed) || crate::pause_root::draw::world_only(ram));
        require_live!(!s.arriving.load(Ordering::Acquire));
        require_live!(crate::modern2_style::orbit());
        require_live!(allowed());
        require_live!(!crate::orbit::wheel_active() || crate::pause_root::draw::enabled());
        require_live!(!crate::upgrade::orbit_busy());
        require_live!(!crate::omni_pc::modal());
        require_live!(!rac_engine::achievements::is_open());
        require_live!(crate::scenery::view().is_none());
        require_live!(!crate::ship_monitor::gs_picture(ram));
        require_live!(rd(ram, crate::addrs::CUR_LEVEL) == Some(self.level));
        require_live!(rd(ram, 0x1d4b48) == Some(5));
        require_live!(rd(ram, 0x1d4b4c) == Some(0));
        require_live!(crate::addrs::exit_flag(ram) == Some(0)); // [b159 P11c-1] 7 and 20 were a constant of the five moved levels
        require_live!(!crate::omni_bind::exit(ram));
        require_live!(!crate::omni_bind::cutscene(ram));
        require_live!(self.camera.valid(ram));
        require_live!(self.camera.core_base(ram) == Some(self.core));
        require_live!(View::read(ram, &self.camera).is_some());
        require_live!(pending || crate::pause_root::draw::world_only(ram));
        true
    }
}

pub(crate) fn owned(c: &Cpu, _: &'static str) -> Option<u64> {
    let field = {
        let slot = locked(&WORLD);
        let trace = rac_engine::draw_gate::diagnostic();
        let Some(w) = slot.as_ref() else {
            if trace { eprintln!("gate37 no world"); }
            return None;
        };
        if crate::pause_root::draw::enabled() && c.pc.checked_sub(0x778) == Some(c.g(31) as u32)
            && PAINT.iter().any(|&(pc, _)| pc == c.pc) {
            locked(&w.jobs.edge).observe(w, c, adjusted_gp(c)?);
        }
        if !w.live(&c.mem.ram) {
            if trace { eprintln!("gate37 world lost"); }
            return None;
        }
        let mut queue = locked(&w.jobs.queue);
        let (rx, first) = &mut *queue;
        if first.is_none() {
            *first = rx.try_recv().ok();
            if trace {eprintln!("gate38 job={} field={}",first.is_some(),w.field);}
            if first.is_none() {
                if trace { eprintln!("gate37 no first job"); }
                return None;
            }
        }
        w.field
    };
    let pc = c.pc;
    if review::REVIEW && review::OBSERVE.iter().any(|&(a,_,_,ra)|a==pc && ra==c.g(31) as u32) {
        review::observe(&c.mem.ram,pc,c.g(31) as u32,
            [c.g(4) as u32,c.g(5) as u32,c.g(6) as u32,c.g(7) as u32],c.g(18) as u32);
        return None;
    }
    let hud_gp = adjusted_gp(c)?;
    let a0 = c.g(4) as u32;
    let replaced=replace(&c.mem.ram, pc, a0, hud_gp);
    static TRACE:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    if *TRACE.get_or_init(||std::env::var_os("RAC_E36_HUD").is_some() && std::env::var_os("RAC_TEST_WINDOW").is_some()) {
        eprintln!("hud36 field={field} pc={pc:#010x} a0={a0:#010x} adjusted_gp={hud_gp:#010x} decision={}",if replaced {"native"} else {"retail"});
    }
    replaced.then_some(field)
}

fn adjusted_gp(c: &Cpu) -> Option<u32> {
    let pc = c.pc;
    let delta: i32 = match pc {
        0x5285b0 | 0x501450 | 0x4f8080 | 0x4f3e68 | 0x502b70 | 0x4e5a20 => -192,
        0x4ee370 | 0x4fdc88 | 0x530b18 | 0x524a50 | 0x526cd0 | 0x529488 => -128,
        0x51f480 | 0x4f6da0 => -64,
        0x517188 | 0x51ca40 | 0x50f850 => 0,
        0x5086c0 | 0x4ec580 => 64,
        0x530e28 | 0x501ae8 => 128,
        0x51dd38 | 0x52f4c8 | 0x53dd80 | 0x4f4b20 => 192,
        0x50b788 => 256,
        0x500f30 => 320,
        0x5203b0 => 0,
        0x5416f0 => 192,
        _ if sites::MESSAGE.iter().chain(sites::COMIC.iter()).any(|&(_,a,_)|pc==a) => 0,
        _ => return None,
    };
    let hud_gp = (c.g(28) as u32).wrapping_add_signed(delta);
    Some(hud_gp)
}
