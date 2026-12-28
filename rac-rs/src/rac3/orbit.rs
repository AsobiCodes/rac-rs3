//! PAL presentation facts. The normal owners still build the actions and own the next input.
use crate::{
	host::owner::{self, Owner},
	modern2_grid as grid, modern2_style,
	modern2_vendor::armor_shop,
	modern2_vendor_page as vp,
};
use rac_engine::vendor_page::silhouette;
use rac_engine::{
	ui::{
		self,
		kit::page::{PageLayout, PageScreen},
		orbit::{Page, pages, paint},
		prim::{Prim, Rect},
	},
	viewer::Gpu,
};
use std::sync::Mutex;
#[path = "orbit/branches.rs"]
pub mod branches;
#[path = "orbit/events.rs"]
pub mod events;
#[path = "orbit/film.rs"]
pub mod film;
#[path = "orbit/gear.rs"]
pub mod gear;
#[path="orbit/companion.rs"]pub mod companion;
#[path = "orbit/front.rs"]
pub mod front;
#[path = "orbit/hero.rs"]
pub mod hero;
#[path = "orbit/locker.rs"]
pub mod locker;
#[path = "orbit/weapon_axes.rs"]
mod weapon_axes;
#[path = "orbit/show.rs"]
pub mod show;
#[path = "orbit/inventory.rs"]
pub mod inventory;

#[derive(Default)]
struct Snapshot {
	suit: Option<u16>,
	wheel: Vec<grid::Cell>,
	active: bool,
    menu_press: bool,
	outer: bool,
	slot: Option<u8>,
	/// quick_pick.rs says which slot is shown; the pad's stick does not.
	driven: bool,
	held: Option<grid::Cell>,
	root_open: bool,
	health: Option<(u32, u32)>,
	armor: String,
	objective: Option<std::sync::Arc<crate::modern2_ms::Facts>>,
	refresh: u8,
}
static STATE: Mutex<Option<Snapshot>> = Mutex::new(None);
fn state() -> std::sync::MutexGuard<'static, Option<Snapshot>> {
	STATE.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn enabled() -> bool {
	modern2_style::orbit()
}
pub(crate) fn wheel_active() -> bool { state().as_ref().is_some_and(|s|s.active) }
struct WheelPicture { pic: u64, cells: Vec<grid::Cell>, slot: usize }
static WHEELS: Mutex<[Option<WheelPicture>; 64]> = Mutex::new([const { None }; 64]);

static INTERACT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(u64::MAX);
pub(crate) fn interaction(pic:u64){INTERACT.store(pic,std::sync::atomic::Ordering::Relaxed);}
pub(crate) fn begin_wheel(k: u64) {
    // Triangle can already be latched in play before the PAL callback
    // becomes active. Its verified committed bank supersedes this sample.
    let pic = k.wrapping_add(1);
    let opening = if crate::retail_ui::locked(pic) && wheel_active() && !crate::pause_root::paused()
        && !crate::debug_keys::hidden() && !crate::omni_pc::modal()
    {
        let last=INTERACT.load(std::sync::atomic::Ordering::Relaxed);
        let was_menu = k.checked_sub(last).is_some_and(|age|age<=2) || crate::story_menu::arena_picture(k)
            || crate::pause_root::owned_picture(k)
            || crate::modern2_vendor::picture(k).is_some();
        let mut guard = state();
        if let Some(s) = guard.as_mut().filter(|s| s.active && was_menu) { s.menu_press = true; }
        guard.as_ref().filter(|s| s.active && !s.menu_press && s.wheel.len() == 8).map(|s| WheelPicture {
            pic, cells: s.wheel.clone(), slot: s.slot.map(usize::from).unwrap_or(8),
        })
    } else { None };
	let mut ring = WHEELS.lock().unwrap_or_else(|e| e.into_inner());
	if k == 0 { ring.fill_with(|| None); }
	ring[pic as usize % 64] = opening;
}

pub(crate) fn wheel_ready(ram: &[u8], callback: u32, field: u64) -> bool {
	// PAL copies the committed bank into eight 0x1c records (L1 41d150).
	// A short tap can select bank two after the pad bit has gone back up.
	let matches = |base: u32| (0..8u32).all(|i| {
		let live = crate::pause_root::rd(ram, callback - 0x300 + 0x1c*i + 0x18);
		live.is_some() && live == crate::pause_root::rd(ram, base + 4*i)
	});
	let mut guard = state();
	// Called only after both live callback words and the paint caller matched.
    // The input latch can already be released on the second bank's last draw.
    let s = guard.get_or_insert_with(Default::default);
    if rac_engine::draw_gate::diagnostic() {
        eprintln!("wheel38 pic={} latch={} first={} second={} live={:?}",field+1,s.active,matches(0x1d4c60),matches(0x1d4c80),
            std::array::from_fn::<_,8,_>(|i| crate::pause_root::rd(ram,callback-0x300+0x1c*i as u32+0x18)));
    }
	let outer = if matches(0x1d4c60) { false } else if matches(0x1d4c80) { true } else { return false };
    // When a new press interrupts the previous bank's close animation,
    // the callback still names the outgoing bank. Preserve the new bank
    // already sampled from the live quick-select records at input time.
    if crate::retail_ui::active() && s.active && !s.menu_press && s.outer != outer
        && s.wheel.len() == 8 { return true; }
	if s.outer != outer || s.wheel.len() != 8 || s.wheel.iter().enumerate().any(|(i, cell)|
		crate::pause_root::rd(ram, callback - 0x300 + 0x1c*i as u32 + 0x18) != Some(cell.item)) {
		s.wheel = grid::wheel_cells(ram, outer);
		s.outer = outer;
	}
	if s.wheel.len() != 8 { return false; }
	let pic = field.wrapping_add(1);
	let mut ring = WHEELS.lock().unwrap_or_else(|e| e.into_inner());
    // The paint callback outlives the stick latch. Keep only the selected
    // index across consecutive submissions of the same bank. All metrics
    // and icons still come from the live callback, never the prior picture.
    let tail = ring[field as usize % 64].as_ref().filter(|v| {
        !s.active && v.pic == field && v.slot < 8 &&
            v.cells.iter().map(|c| c.item).eq(s.wheel.iter().map(|c| c.item))
    });
    let slot = s.slot.map(usize::from).or_else(|| tail.map(|v| v.slot)).unwrap_or(8);
    let current = &mut ring[pic as usize % 64];
	if current.as_ref().is_none_or(|v| v.pic != pic || v.slot != slot || v.cells != s.wheel) {
		*current = Some(WheelPicture { pic, cells: s.wheel.clone(), slot });
	}
	true
}
pub(crate) fn release_wheel(ram: &[u8], callback: u32, field: u64, committed: u64) {
    // When a weapon was committed, PAL stops drawing its selection with
    // the XP pass. The trailing disc-only calls apply to neutral wheels.
    let selected = WHEELS.lock().unwrap_or_else(|e| e.into_inner())[committed as usize % 64]
        .as_ref().is_some_and(|p| p.pic == committed && p.cells.get(p.slot).is_some_and(|c| c.ammo.is_some()));
    if !selected && crate::retail_ui::instruments::wheel_item(committed).is_none() {
        let _ = wheel_ready(ram, callback, field);
    }
}

// An interaction can take Triangle inside the same EE step. The input
// latch alone no longer grants a wheel after losing the follow camera.
pub(crate) fn end_wheel(ram:&[u8],pic:u64) {
    if !crate::camera_mode::walk(ram) && crate::retail_ui::instruments::wheel_item(pic).is_none() {
        let mut ring=WHEELS.lock().unwrap_or_else(|e|e.into_inner());
        if ring[pic as usize%64].as_ref().is_some_and(|p|p.pic==pic && p.slot==8) {
            ring[pic as usize%64]=None;
        }
    }
}
static WARM: Mutex<(u32,Vec<u16>)> = Mutex::new((0,Vec::new()));
pub(crate) fn warm_wheel(ram:&[u8],root:u32) {
    let mut w=WARM.lock().unwrap_or_else(|e|e.into_inner());
    if w.0==root || root==0 {return;}
    let Some(models)=grid::wheel_models(ram,root) else {return};
    *w=(root,models);
}

pub fn suit() -> Option<u16> {
	state().as_ref()?.suit
}

/// A mod can open its hero page directly from a shop before the first
/// pause. Publish only the appearance, without opening the pause root.
pub(crate) fn vendor_suit(ram: &[u8]) {
	let id = hero::suit(armor_shop::equipped_tier(ram));
	if id.is_some() { vp::armor_pose(ram); }
	state().get_or_insert_with(Default::default).suit = id;
}

/// Sample only the already latched wheel. The input filter still owns stick thresholds, pad priority and equip on release.
pub fn wheel_open(ram: &[u8], on: bool, outer: bool) {
	if !enabled() {
		return;
	}
	let mut lock = state();
	let s = lock.get_or_insert_with(Default::default);
	if !on {
		s.active = false;
        s.menu_press = false;
		s.slot = None;
		s.driven = false;
		s.wheel.clear();
		return;
	}
    if !s.active && crate::retail_ui::active() && crate::pause_root::paused() {
        s.menu_press = true;
    }
	if !s.active || s.wheel.is_empty() || (s.outer != outer && (!crate::pause_root::draw::enabled() || crate::retail_ui::active())) {
		s.outer = outer;
		s.wheel = grid::wheel_cells(ram, outer);
		s.active = true;
	}
}
/// The slot shown bright, from the wheel's own pointer (`quick_pick.rs`).
pub fn point(slot: Option<u8>) {
	if let Some(s) = state().as_mut() {
		(s.slot, s.driven) = (slot, true);
	}
}
pub fn axes(sticks: [u8; 4]) {
	if let Some(s) = state().as_mut().filter(|s| s.active && !s.driven) {
		let (x, y) = (sticks[2] as f32 - 128., sticks[3] as f32 - 128.);
		if x.hypot(y) > 32. {
			s.slot = Some(crate::mouse_qs::cell_of(x, y, s.slot));
		}
	}
}
pub fn capture_suit(ram: &[u8], up: bool, root: u32) {
	let mut lock = state();
	let s = lock.get_or_insert_with(Default::default);
	if up {
		vp::armor_pose(ram);
		s.suit = hero::suit(armor_shop::equipped_tier(ram)); // [P86 UI] the chosen appearance first, as in the game
		if !s.root_open {
			s.held = grid::equipped_cell(ram, root);
			use crate::pause_root::{rd, text};
			s.health = rd(ram, 0x1a7430)
				.zip(rd(ram, 0x142668))
				.filter(|&(hp, max)| hp <= max && (1..=999).contains(&max));
			s.armor = crate::menu_sites::text_bank(ram, root)
				.and_then(|(a, n)| text(ram, a, n, 0x13ec + armor_shop::equipped_tier(ram)?))
				.unwrap_or_default();
			s.refresh = 0;
		}
		if s.refresh == 0 || s.refresh == 16 || s.refresh == 60 {
			s.objective = crate::modern2_ms::overview(ram, root);
		}
		s.refresh = s.refresh.saturating_add(1);
	}
	s.root_open = up;
}
/// [P86 UI] Glad on the title, shaken only below a quarter of his nanotech, else calm.
fn mood() -> hero::Mood {
	if crate::host::owner::current() == Owner::Title {
		return hero::Mood::Glad;
	}
	let low = state().as_ref().and_then(|s| s.health).is_some_and(|(hp, max)| hp * 4 < max);
	if low { hero::Mood::Weary } else { hero::Mood::Calm }
}
pub fn root(g: &mut Gpu, s: &PageScreen, l: &mut PageLayout, prims: &mut Vec<Prim>) {
	let Some(sh) = s.shell.as_ref() else { return };
	let mut p = Page::new(1);
	let id = suit();
	p.model(id, rac_engine::vendor_page::thumbnail(id));
	p.grounded = true;
	p.still = true; // [P86 UI] he looks at the player
	p.heading = 0.22;
	p.body = Rect::new(414., 99., 452., 452.);
	let lang = crate::host_screens::look().lang.min(4);
	let mut rows = Vec::new();
	let mut objective = None;
	if let Some(snapshot) = state().as_ref() {
		if let Some((hp, max)) = snapshot.health {
			rows.push(("Nanotech".into(), format!("{hp} / {max}")));
		}
		rows.push((
			["Bolts", "Boulons", "Bolts", "Guitones", "Bolt"][lang].into(),
			paint::amount(&sh.bolts),
		));
		if let Some(c) = snapshot.held.as_ref().filter(|c| !c.name.is_empty() && !c.name.starts_with('#')) {
			rows.push((c.title().to_owned(), c.label()));
		}
		if !snapshot.armor.is_empty() {
			rows.push((
				["Armor", "Armure", "Panzerung", "Armadura", "Armatura"][lang].into(),
				snapshot.armor.clone(),
			));
		}
		objective = snapshot.objective.clone();
	}
	let facts = objective
		.or_else(crate::modern2_ms::facts)
		.filter(|m| !sh.site.is_empty() && m.place.contains(&sh.site));
	let image = facts.as_ref().and_then(|m| crate::modern2_ms_pic::show(m)[0]);
	let mission = facts
		.as_ref()
		.and_then(|m| m.missions.get(m.selected).map(|v| (v.title.as_str(), m.desc.as_str())))
		.unwrap_or_default();
	prims.clear();
	pages::pause(
		prims,
		s,
		l,
		&rows,
		image,
		mission,
		["Status", "État", "Status", "Estado", "Stato"][lang],
	);
	crate::hero_tree::root(prims);
	g.ui_gpu.orbit.show(p);
}
pub fn branch(g: &mut Gpu, id: u32, s: &PageScreen, l: &mut PageLayout, prims: &mut Vec<Prim>) {
	if !enabled() {
		return;
	}
	paint::branch(s, l, prims);
	let mut page = Page::new(id);
	if s.dialog.is_none() && !matches!(id, 50 | 60..=66) {
		let topic = if id == 43 {
			crate::modern2_help::facts().map(|f| (f.kind, f.cur))
		} else {
			None
		};
		branches::list(&mut page, prims, id, topic);
	}
	g.ui_gpu.orbit.show(page);
}
fn wheel(g: &mut Gpu, pic: u64) -> bool {
	let (cells, slot) = if crate::pause_root::draw::enabled() {
		let ring = WHEELS.lock().unwrap_or_else(|e| e.into_inner());
		let Some(frame) = ring[pic as usize % 64].as_ref().filter(|v| v.pic == pic) else { return false };
		(frame.cells.clone(), frame.slot)
	} else {
		let lock = state();
		let Some(s) = lock.as_ref().filter(|s| s.active && !s.wheel.is_empty()) else {
			return false;
		};
		(s.wheel.clone(), s.slot.map(usize::from).unwrap_or(8))
	};
    // A PAL XP call identifies the actual selected weapon, including
    // the release animation and a bank change before the stick moved.
    let slot = if crate::retail_ui::locked(pic) {
        crate::retail_ui::instruments::wheel_item(pic)
            .and_then(|item| cells.iter().position(|c| c.item == item))
            .unwrap_or(slot)
    } else { slot };
	vp::prepare(cells.iter().filter_map(|c| c.model));
	if rac_engine::draw_gate::diagnostic() {
        eprintln!("wheel38 present={pic} slot={slot} items={:?} selected={:?} xp={:?}",
            cells.iter().map(|c|c.item).collect::<Vec<_>>(),
            cells.get(slot).map(|c| (&c.name, c.tier, c.ammo)),
            crate::retail_ui::instruments::wheel_item(pic));
    }
    let items = cells.iter().map(|c| inventory::item(c, None, true)).collect::<Vec<_>>();
	if std::env::var_os("RAC_E47").is_some() {
        eprintln!("pc-wheel: pic={pic} missing={}",items.iter().filter(|i|i.live && i.id.is_none()).count());
    }
    let mut p = Page::new(90);
	let mut out = Vec::new();
	pages::wheel(&mut out, &items, slot, &mut p);
    if crate::retail_ui::locked(pic) {
        if let Some(cell) = cells.get(slot) {
            crate::retail_ui::instruments::wheel(&mut out, pic, cell.item);
        }
    }
    p.heading=gear::angle(p.model);
	g.ui_gpu.set_scene(out);
	g.ui_gpu.orbit.show(p);
	true
}
/// Called after picture ownership and gap handling, before the existing reveal pass.
/// A transient scene replay carries presentation only, never stale interactive controls.
pub fn finish(g: &mut Gpu, world: bool, iso: &str, held: bool, pic: u64) {
	if enabled() && !ui::gpu::refused() && crate::omni_pc::modal() && crate::mod_page::up() {
		return; // the mod's page is drawn after this and keeps its stage
	}
	if !enabled() || ui::gpu::refused() || crate::omni_pc::modal() {
		if !enabled() && g.ui_gpu.orbit.active() {
			*state() = None;
		}
		g.ui_gpu.orbit.close();
		return;
	}
	vp::disc(iso);
    if world && crate::retail_ui::locked(pic) {
        let mut w=WARM.lock().unwrap_or_else(|e|e.into_inner());
        if !w.1.is_empty() {
            vp::prepare(w.1.iter().copied());
            w.1.retain(|&m|silhouette(Some(m)).is_none());
        }
    }
	let has = g.ui_gpu.scene().is_some_and(|s| !s.is_empty());
	let owner = owner::current();
	let open = ui::is_open() || rac_engine::achievements::is_open() || owner.captures_pointer() || crate::pause_root::paused();
	let mut wheel_up = false;
	if !g.ui_gpu.orbit.scheduled() {
		if has && held && g.ui_gpu.orbit.active() {
			g.ui_gpu.orbit.repeat();
		} else if has && open {
			let mut out = g.ui_gpu.scene().unwrap().to_vec();
			paint::adapt(&mut out);
			if !out.is_empty() {
				let mut p = Page::new(100 + owner as u32);
				if owner == Owner::Comic {
					pages::comic(&mut p, &mut out);
				}
				if ui::is_open() {
					p.preview = pages::editor(&mut p, &mut out);
				}
				g.ui_gpu.set_scene(out);
				g.ui_gpu.orbit.show(p);
			}
		} else if world && !open {
			wheel_up = wheel(g, pic);
		}
	}
	if !g.ui_gpu.orbit.scheduled() && held && !has && !crate::pause_root::draw::enabled() {
		// The picture owner is known but its first widget has not arrived yet.
		// A non-interactive glass frame covers only that owned gap.
		let mut out = Vec::new();
		paint::header(&mut out, "", "");
		g.ui_gpu.set_scene(out);
		g.ui_gpu.orbit.show(Page::new(99));
	}
	if !g.ui_gpu.orbit.scheduled() {
		g.ui_gpu.orbit.close();
		return;
	}
	if wheel_up || held || (crate::pause_root::paused() && owner != Owner::Story) {
		use rac_engine::viewer::targets::{RETAIL_HD_TEX, RETAIL_OV_TEX};
		g.hud.retain(|q| q.tex != RETAIL_HD_TEX && q.tex != RETAIL_OV_TEX);
	}
	if let Some(id) = g.ui_gpu.orbit.requested() {
		if let Some(asset) = ui::orbit::exhibits::make(id).or_else(|| vp::stage_asset(id)) {
			g.ui_gpu.orbit.supply(id, asset);
		}
	}
	hero::tick(g, iso, mood()); // [P86 UI]
	let (_, s) = crate::modern_open::page_pad();
	g.ui_gpu.orbit.stick([s[0], s[1]]);
}
