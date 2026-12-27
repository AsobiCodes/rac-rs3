//! SCES-52456. No replacement result participates in the emission decision.
pub(crate) mod pages;
mod sites;
mod art;
mod bound;
mod frames;
pub(crate) mod instruments;
pub(crate) mod local_area;
mod widgets;
mod late;
mod owners;
pub(crate) mod screens;
mod owner_sites;
mod results;
pub(crate) mod cut;
mod cut_sites;
pub(crate) mod sight;
mod portraits;
pub(crate) mod text;

use crate::{
    modern2_style::{self, Style},
    pause_root::rd,
};
use ee_oracle::cpu::Cpu;
use rac_engine::{
    draw_gate::Row,
    retail_layer::{Draw, Policy},
    viewer::Gpu,
};
use std::sync::{
    OnceLock,
    atomic::{AtomicU64, Ordering},
};

const N: usize = 64;
static STAMPS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
// The producer waits for the EE before changing this. The renderer uses STAMPS.
static CURRENT: AtomicU64 = AtomicU64::new(0);

/// [b159 P12d-1] The rows of the lock are always there, so the exe itself decides, field by field (`wanted`). It was the start script's
/// RAC3_RETAIL_UI=off: no lock from the launcher, by a double click, or after Modern 3.0 was picked in the game.
/// RAC3_RETAIL_UI=keep = the earlier overlay behaviour (comparison runs, our own tool -OldUi).
pub fn requested() -> bool {
    static SET: OnceLock<bool> = OnceLock::new();
    *SET.get_or_init(|| !std::env::var("RAC3_RETAIL_UI").is_ok_and(|s| s == "keep"))
}

/// [b159 P12d-1] The style in force has native pages and a native HUD for everything: the PS2 UI is off. Modern 1.0 / 2.0 have no native
/// HUD yet: they keep the retail one.
pub fn wanted() -> bool {
    requested() && modern2_style::style() == Style::Modern3
}

pub fn active() -> bool {
    CURRENT.load(Ordering::Acquire) != 0
}

pub fn locked(pic: u64) -> bool {
    pic != 0 && STAMPS[pic as usize % N].load(Ordering::Acquire) == pic
}

pub fn begin(ram: &[u8], pic: u64) {
    if !requested() {
        return;
    }
    if pic == 1 {
        for tag in &STAMPS {
            tag.store(0, Ordering::Release);
        }
    }
    let level = rd(ram, crate::addrs::CUR_LEVEL);
    let single = matches!(level, Some(0..=14 | 16..=24 | 26..=36 | u32::MAX));
    let on = single && wanted();
    let stamp = if on { pic } else { 0 };
    STAMPS[pic as usize % N].store(stamp, Ordering::Release);
    CURRENT.store(stamp, Ordering::Release);
    rac_engine::retail_layer::census::begin(pic);
    if on {
        rac_engine::retail_layer::picture_calls::begin(pic);
        instruments::begin(pic);
        text::begin(pic);
        screens::begin(pic);
        crate::story_menu::begin_arena(pic);
        pages::begin(pic);
        crate::battle_menu::snapshot::begin(pic);
    }
}

pub fn end(ram: &[u8], pic: u64) {
    if !locked(pic) {
        return;
    }
    pages::sample(ram, pic);
    crate::pause_root::draw::publish_state(ram, pic);
}

pub fn policy(field: u64) -> Option<Policy> {
    locked(field).then_some(Policy { field, exclusive_page: crate::battle_menu::snapshot::chart(field)
        || crate::battle_menu::snapshot::from_chart(field), picture, restore, needs_art: instruments::pending, source_art: instruments::resolve })
}

/// The rule of `policy` for a picture that is drawn beside ours (split_view.rs): which pieces of the game's own picture are its scene, not its HUD.
pub fn scene_rule(field: u64) -> Policy {
    Policy { field, exclusive_page: false, picture, restore, needs_art: |_| false, source_art: |_, _| {} }
}

fn restore(bb: u64, rr: u64) -> bool {
    let dst = (bb >> 32) & 0x3fff;
    (0x1e00..0x2c00).contains(&dst)
        && dst % 64 == 0
        && bb >> 48 & 63 == 1
        && bb >> 56 & 63 == 1
        && rr == 0x40_0000_0040
}

fn picture(d: &Draw) -> Option<&'static str> {
    // The frozen picture is never a world effect, even if its TEST changes.
    if d.at & 0x10 != 0 && d.texture & 0x3_ffff_ffff == 0x2_a802_1e00 {
        return None;
    }
    if crate::ship_monitor::portrait_setup(d) {
        return Some("offscreen portrait setup");
    }
    // The aiming sight is a strip in the plane of the glass with its depth test on (TEST 0x5380b, z 0xfffff3): art of the screen, not of
    // the world. The full-screen effects of the same form are known by their submission (picture_calls).
    // The same for flat pieces without a texture (0x4c, z 0xfffff0): the game draws the ammo bars of the wheel's eight places with the depth
    // test of the wheel still on (0x513f1), also while the wheel closes, when our page no longer covers them. A piece over the whole
    // picture stays: a fade, not a bar.
    let [l, t, r, b] = d.bounds;
    let whole = l <= 1 && r >= 510 && t <= 1 && b >= 414;
    if d.world_layer && !(d.screen_plane && (d.at == 0x154 || (d.at & 0x10 == 0 && !whole))) {
        return Some("depth-tested world");
    }
    // Screen washes and cinema mattes have no texture and uniform colour.
    // Test the whole extent after XYOFFSET. No button or texture exception.
    if !d.uniform || d.at & 0x10 != 0 || !matches!(d.ty, 3..=6) {
        return None;
    }
    let [l, t, r, b] = d.bounds;
    if l > 1 || r < 510 {
        return None;
    }
    if t <= 1 && b >= 414 {
        return Some("screen wash");
    }
    if d.colour[..3] == [0, 0, 0]
        && (d.colour[3] >= 0x7f || d.at & 0x40 == 0)
        && (1..=90).contains(&(b - t))
        && (t <= 1 || b >= 446)
    {
        return Some("letterbox");
    }
    None
}

pub fn register(rows: &mut Vec<Row>) {
    if !requested() {
        return;
    }
    for &(_, _, entry, len, hash, ra) in bound::HANDS.iter().chain(frames::FRAMES).filter(|s|s.5!=0) {
        rows.push(Row {
            entry, len, hash, from: Some(ra), kind: "retail-layer",
            owned: |_, _| None, logic: None,
        });
    }
    cut::register(rows);
    for &(_, _, entry, len, hash) in sites::SITES {
        rows.push(Row {
            entry,
            len,
            hash,
            from: None,
            kind: "retail-layer",
            owned: |_, _| None,
            logic: None,
        });
    }
}

// Rows have already passed the oracle's hash check at binding. An address
// shared by multiple overlays needs a second check to select the right ABI.
pub fn entry(c: &Cpu, rows: &[Row]) -> Option<bool> {
    if !active() {
        return None;
    }
    let pc = c.pc;
    let ra = c.g(31) as u32;
    let pic = CURRENT.load(Ordering::Acquire);
    let matches = |r: &Row| {
        rows.iter()
            .all(|other| other.hash == r.hash && other.len == r.len)
            || ee_oracle::rec::hash(&c.mem, pc, pc + r.len) == r.hash
    };
    if let Some(h) = rows.iter().find(|r| r.kind=="retail-layer" && r.from==Some(ra) && matches(r)) {
        // The requested planet can change before the resident overlay.
        // Match the exact bound implementation, including its calling JAL.
        if let Some(&(overlay, role, ..)) = bound::HANDS.iter().chain(frames::FRAMES).find(|s|
            s.2==pc && s.4==h.hash && s.5==ra) {
            let _ = instruments::capture(c,pic,role,overlay);
            // The texture directory is a lookup with a result. Only the leaf
            // painters return early, even when extraction failed.
            rac_engine::retail_layer::census::call(c, pic, role, role != "terrain");
            return Some(role!="terrain");
        }
    }
    let layer = rows
        .iter()
        .find(|r| r.kind == "retail-layer" && r.from.is_none() && matches(r));
    if let Some(cut) = layer.and_then(|r| cut::entry(c, pic, r.hash)) {
        return Some(cut);
    }
    let source = layer
        .and_then(|r| sites::SITES.iter().find(|s| s.2 == pc && s.4 == r.hash));
    // A matched parent may publish a page, never veto guest traversal.
    for r in rows.iter().filter(|r| r.kind != "retail-layer" && matches(r)) {
        owners::screen(c, pic, r.kind, r.from);
    }
    // Credit, story and acquisition readers collect native data. A successful
    // reader cannot short-circuit a mixed routine or decide what reaches GS.
    for r in rows
        .iter()
        .filter(|r| r.from.is_none_or(|a| a == ra) && r.kind != "retail-layer" && matches(r))
    {
        match r.kind {
            // Caller-specific PAL emitters outside the common primitive family.
            "shop-offer" | "shop-armor" if source.is_none() => return Some(true),
            "orbit-intro" if ra == 0x38a8d4 => (), // screen owner carries the live binding
            "c11-demo" => (), // the screen owner reads both copy and timer
            "hud-notice" | "orbit-tier" | "orbit-earned" => {
                // These aliases share the same hashed queue paint. Registration
                // keeps only one of them. Give the specialized page first claim.
                if r.kind != "hud-notice" && (r.owned)(c, r.kind).is_some() {
                    return Some(true);
                }
                // Verified paint-only notice leaf, after the update/mode test.
                // Its bracket fill can bypass the generic GS layer policy.
                // Capture the complete native panel, then stop both text loops
                // and the surround together, even on a failed native read.
                if !crate::native_hud::observe_ui(c) {
                    screens::notice_slot(c, pic);
                }
                if rac_engine::draw_gate::diagnostic() {
                    eprintln!("ui-off field={pic} class=notice entry={pc:x} caller={ra:x} cut=true");
                }
                return Some(true);
            }
            "c13-hacker" | "hud-group" | "hud-boss" => (),
            k if k.starts_with("wheel-") || k.starts_with("orbit-")
                || k.starts_with("c1")
                || k.starts_with("c09")
                || matches!(k, "front-box" | "world-box" | "pause-box") =>
            {
                let _ = (r.owned)(c, r.kind);
            }
            _ => (),
        }
    }
    let Some(&(overlay, kind, _, _, _)) = source else {
        return Some(false);
    };
    let cut = match kind {
        "group" => {
            // Container, not an emitter. Preserve traversal, clipping and
            // per-child visibility so nested text still reaches the text hand.
            if instruments::capture(c,pic,kind,overlay as u32).is_none() {
                crate::native_hud::observe_ui(c);
            }
            false
        }
        // Full rails are sampled together at the owning group. Do not also
        // submit the legacy partial (fill plus a synthetic percentage).
        "graphic" | "icon" | "sprite" | "quad" | "flat" | "icon-alt" =>
            owners::dispatch(c,pic,kind,overlay as u32).unwrap_or(true),
        "text" => {
            if !owners::letter(c, pic, overlay as u32) {
                text::capture(c, pic);
            }
            true
        }
        "dim" => {
            // The verified PAL full-screen colour leaf takes RGBA in a0..a3.
            // Damage uses aa/00/00 and a live GS alpha (range 0..80).
            // Own this class before the world compositor sees the packet.
            if [c.g(4) as u32, c.g(5) as u32, c.g(6) as u32] == [0xaa,0,0]
                && c.g(7) as u32 <= 128 && sites::PICTURE.contains(&(pc,ra)) {
                let alpha = c.g(7) as u32 as f32 / 128.;
                instruments::with(pic, |b| b.damage = Some(alpha));
                if rac_engine::draw_gate::diagnostic() { eprintln!("damage46 pic={pic} alpha={alpha}"); }
                true
            } else { !sites::PICTURE.contains(&(pc, ra)) }
        },
        _ => true,
    };
    rac_engine::retail_layer::census::call(c, pic, kind, cut);
    if rac_engine::draw_gate::diagnostic() {
        eprintln!("ui-off field={pic} class={kind} entry={pc:x} caller={ra:x} cut={cut}");
    }
    Some(cut)
}

pub fn draw(g: &mut Gpu, pic: u64, movie: bool) {
    screens::clear();
    if !locked(pic) {
        return;
    }
    g.hud
        .retain(|q| q.tex != rac_engine::viewer::targets::RETAIL_HD_TEX);
    if crate::battle_menu::snapshot::chart(pic) || crate::battle_menu::snapshot::from_chart(pic) {
        g.hud.retain(|q| q.tex != rac_engine::viewer::targets::RETAIL_OV_TEX);
        return;
    }
    if movie || rac_engine::ui::is_open() || crate::omni_pc::modal() {
        return;
    }
    if (crate::orbit_passage::loading(pic) || crate::orbit_passage::saving(pic))
        && g.ui_gpu.scene().is_some_and(|s| !s.is_empty()) { return; }
    // The wheel has already consumed its selected cell, text and XP.
    if g.ui_gpu.orbit.wheel_scheduled() { return; }
    if !pages::draw(g, pic) {
        // Hide HUD (F4): the panels are gone, so nothing here may put their texts back as loose boxes (report DC-R3-HUDFREE).
        let bare = crate::debug_keys::hidden() && !crate::menu_keys::paused() && !crate::menu_keys::asks();
        if !bare && !g.ui_gpu.orbit.scheduled() {
            instruments::draw(g, pic);
        }
        screens::draw(g, pic);
        if !bare && !screens::save_owned(pic) { text::draw(g, pic); }
    }
}

// On no-job vblanks and standalone -> world transitions the GS icon route
// may have no entry. Keep just the native values for this exact submission.
type Hud = std::sync::Arc<rac_engine::ui::hud::Frame>;
static HUD: std::sync::Mutex<[Option<(u64,Hud)>;N]> = std::sync::Mutex::new([const {None};N]);
pub fn stage_hud(pic:u64, frame:Option<&rac_engine::ui::hud::Frame>) {
    let mut ring=HUD.lock().unwrap_or_else(|e|e.into_inner());
    ring[pic as usize % N]=frame.filter(|f| f.panels.iter().any(Option::is_some))
        .map(|f|(pic,Hud::new(f.clone())));
}
pub(crate) fn weapon_panel(pic: u64) -> bool {
    HUD.lock().unwrap_or_else(|e|e.into_inner())[pic as usize % N]
        .as_ref().is_some_and(|(k,f)| *k == pic && f.panels[0].is_some())
}

pub(crate) fn play_panels(pic: u64) -> bool {
    HUD.lock().unwrap_or_else(|e|e.into_inner())[pic as usize % N]
        .as_ref().is_some_and(|(k,f)| *k == pic && f.panels[..3].iter().any(Option::is_some))
}
pub fn world_hud(g:&mut Gpu,pic:u64) {
    let ring=HUD.lock().unwrap_or_else(|e|e.into_inner());
    if let Some((_,f))=ring[pic as usize % N].as_ref().filter(|(k,_)|*k==pic) {
        if rac_engine::draw_gate::diagnostic() {
            let mask=f.panels.iter().enumerate().fold(0u64,|m,(i,p)|m | ((p.as_ref().is_some_and(|p|p.alpha>0.) as u64)<<i));
            eprintln!("ui-native field={pic} slots={mask:x}");
        }
        if g.ui_gpu.scene().is_some_and(|s| s.is_empty()) {
            g.ui_gpu.discard_pending_page();
        }
        g.ui_gpu.set_world_hud(f.clone());
    }
}

// Inspect the page before any generic text can accidentally qualify its
// decoration. A backdrop, frame, divider or whitespace alone is not content.
pub fn validate_page(g:&mut Gpu,pic:u64) {
    use rac_engine::ui::prim::Prim;
    let ui=&mut g.ui_gpu;
    let page=ui.orbit.scheduled() || ui.scene().is_some_and(|s|s.iter().any(|p|matches!(p,Prim::Backdrop{..})));
    if !page {return;}
    let wheel = ui.orbit.wheel_scheduled();
    // A verified radial page paints eight wedges. Its item artwork can be
    // either atlas images or vector badges, even with no focused wedge.
    let content=ui.scene().is_some_and(|s| (wheel && !s.is_empty()) || s.iter().any(|p|
        matches!(p,Prim::Text(t) if t.colour.a!=0 && t.px>0. && !t.text.trim().is_empty())));
    if !content {
        ui.discard_pending_page();
        // The last committed native layout remains available to Hold.
        if rac_engine::draw_gate::diagnostic() {eprintln!("ui-field field={pic} empty-page discarded");}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coverage() {
        for lv in [-1].into_iter().chain(1..=14).chain(16..=24).chain(26..=36) {
            for name in [
                "group", "text", "graphic", "quad", "sprite", "dim", "restore", "flat", "icon",
                "icon-alt",
            ] {
                let hits = sites::SITES
                    .iter()
                    .filter(|s| s.0 == lv && s.1 == name)
                    .count();
                assert_eq!(
                    hits,
                    usize::from(lv != -1 || !matches!(name, "restore" | "icon-alt"))
                );
            }
        }
        assert!(!sites::PICTURE.contains(&(0x406f28, 0x47d374)));
        assert!(sites::PICTURE.contains(&(0x406f28, 0x404f34)));
    }
}
