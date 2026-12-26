//! [PC] [b16 M2] The window side of R&C3's PC Options page (port of rac2/host/menu.rs; the engine's `ui::menu_host` owns the page,
//! the door is modern_open.rs, the rows modern_menu.rs): the display-frame step (the "PC OPTIONS" entry while the retail Options page
//! is up, opening on the door's request, the page's pad and draw list, the retail menu overlay hidden behind the page while the engine
//! draws the world) and the window's keys, mouse and focus loss while the page is up. A frame without the page and without the
//! retail Options page costs two flag reads.
#[path = "classic_pause.rs"]
mod classic_pause;
use crate::modern2_pause::{self, Look};
use crate::host::owner::{self, Owner};
use crate::{modern_label, modern_open, pause_root};
use rac_engine::ui::font::FontMeasure;
use rac_engine::ui::kit::data::HintKind;
use rac_engine::ui::kit::page::{PageHit, PageLayout, PageScreen};
use rac_engine::ui::kit::{ach_page, page_draw, Scale};
use rac_engine::achievements as ach;
use rac_engine::ui::{self, gpu as ui_gpu, menu_host, MouseButton as UiButton, MouseEvent};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use rac_engine::viewer::targets::{RETAIL_HD_TEX, RETAIL_OV_TEX};
use rac_engine::viewer::Gpu;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

/// Display-frame step, before the draw. `world`: the engine draws the world this frame (then the game's menu overlay is left out
/// behind the page, so its blur shows the world alone; without the world the GS picture stays). `pic`: [b21 M] the GS field of the
/// picture the overlay shows (the modern root owns a picture by the field it was drawn from, pause_root.rs `owned_picture`).
/// [b73 M2] This owned run of root pictures: (a real root page drew, the first GS field without facts): bounds `opening_prims` to
/// the OPENING (never the closing dims, where pause_hold.rs repeats the last real page).
static OPENING: Mutex<(bool, Option<u64>)> = Mutex::new((false, None));

pub fn step(g: &mut Gpu, world: bool, pic: u64) {
	if !pause_root::owned_picture(pic) {
		*OPENING.lock().unwrap_or_else(|e| e.into_inner()) = (false, None);
	}
	pages(g, world, pic);
	guard(g, world, pic);
}

/// The retail menu shows only in a frame where no modern page drew while its picture was pushed: (1) an owned pause picture
/// without the world (PS2 picture, no camera yet, the level not native's) used to keep the GS picture with the retail menu in it:
/// now the pages draw there too and the retail picture is left out (the page over black, as the title); (2) a pause page no modern
/// rule owns (an unknown page, a reader's late first field): the engine's `page_hold::Guard` covers it with the last modern scene
/// for up to `MAX_HOLD` fields after a modern draw and logs each run once (pause_root.rs names the retail handler); a longer run is a
/// page with no modern twin and shows. Classic / Original style and a refused UI pipe: nothing changes.
fn guard(g: &mut Gpu, world: bool, pic: u64) {
	use rac_engine::ui::page_hold::{Guard, LastScene};
	static GUARD: Mutex<(Guard, LastScene)> = Mutex::new((Guard::new(), LastScene::new()));
	let mut st = GUARD.lock().unwrap_or_else(|e| e.into_inner());
	let (guard, last) = &mut *st;
	let modern = !ui_gpu::refused() && crate::modern2_style::style().modern();
	let owned = pause_root::owned_picture(pic);
	// [UI-M]
	// This also runs on smooth redraws of the same GS field. Use the
	// exact draw decision, never the latest pause state or a previous scene
	// as authority for a different page. Keep the map's crop and title BG.
	if crate::retail_ui::locked(pic) {
        // Only the filtered effects plane remains. Never drop P with the old page veto.
        g.hud.retain(|q|q.tex!=RETAIL_HD_TEX);
        return;
    }
	if modern && pause_root::draw::enabled() {
		if owned || crate::p2k_box::picture(pic) {
			g.hud.retain(|q| q.tex != RETAIL_OV_TEX && q.tex != RETAIL_HD_TEX);
		}
		return;
	}
	let drew = g.ui_gpu.scene().is_some_and(|p| !p.is_empty());
	// A pause / PC page (not the gameplay key prompts, cue_keys.rs, which also draw a scene).
	let page = drew && modern && (pause_root::paused() || owned);
	if page {
		if let Some(p) = g.ui_gpu.scene() { last.record_if_changed(p, ()); }
	}
	let retail = g.hud.iter().any(|q| q.tex == RETAIL_OV_TEX || q.tex == RETAIL_HD_TEX);
	let up = modern && retail && pause_root::paused() && !owned && !crate::p2k_box::picture(pic);
	let s = guard.step(pic, up, page);
	if s.log {
		static LOGS: AtomicU64 = AtomicU64::new(0);
		if LOGS.fetch_add(1, Relaxed) < 20 {
			eprintln!("rac3: modern guard: field {pic}: a retail pause page with no modern page ({})", if s.cover { "covered by the last modern page" } else { "shown" });
		}
	}
	let cover = s.cover && !last.is_empty();
	// An owned picture without the world: the retail picture never shows under (or instead of) the page; with no fresh draw
	// host/pause_hold.rs `finish` repeats the page (bounded: past `MAX_HOLD` fields without a draw the retail picture is back).
	let bare = modern && owned && !world && retail && (page || guard.recent(pic) && !last.is_empty());
	if cover || bare {
		g.hud.retain(|q| q.tex != RETAIL_OV_TEX && q.tex != RETAIL_HD_TEX);
	}
	if cover && !drew {
		g.ui_gpu.set_scene(last.repeat());
	}
}

fn pages(g: &mut Gpu, world: bool, pic: u64) {
	// [b17 F, tour 16] R&C3's menus take Triangle as Back: the page reads (and its hints show) Triangle = Back, Circle = View game.
	rac_engine::ui::input::set_triangle_back(true);
	let style = crate::modern2_style::sync(); // [b20 U] the engine skin follows the Menu style (Modern 2.0 by default)
	let refused = ui_gpu::refused();
	modern_open::set_gpu_refused(refused);
	if world && ach::is_open() && !ach::hosted() {
		*lock() = None;
		g.hud.retain(|q| q.tex != RETAIL_OV_TEX && q.tex != RETAIL_HD_TEX);
		return;
	}
	let was_open = ui::is_open();
	let request = modern_open::take_open();
	if !was_open && request.is_none() {
        // These are exact post-step owners, including the first field
        // before pause_root exists and presentations without a world camera.
        if !refused && crate::retail_ui::locked(pic) {
            use crate::battle_menu::snapshot;
            if (snapshot::missions(pic).is_some()
                && Owner::Missions.draw(|| crate::host_screens_sub4::page(g, pic)))
                || (snapshot::picker(pic).is_some() && Owner::Battle.draw(|| crate::battle_menu::page(g, pic))) {
                *lock() = None;
                return;
            }
        }
        if crate::retail_ui::locked(pic) && crate::retail_ui::pages::returning_to_play(pic) {
            *lock() = None;
            return;
        }
		// [UI-M]
		// An unknown retail subpage must never inherit the previous reader's
		// input targets or be covered for MAX_HOLD by its predecessor.
		if style.modern() && pause_root::draw::enabled() && pause_root::draw::retail_picture(pic) {
			*lock() = None;
			return;
		}
		if !refused && (Owner::Card.draw(|| crate::story_menu::card::page(g, pic))
			|| Owner::Story.draw(|| crate::story_menu::page(g, pic))
			|| Owner::Comic.draw(|| crate::comic_pause::page(g, pic))) {
			*lock() = None;
			return;
		}
		// [b20 U] The Modern 2.0 pause root over the world (pause_root.rs facts exist only in the Modern style).
		if !refused && !world && (Owner::Battle.draw(|| crate::battle_menu::page(g, pic)) || Owner::Title.draw(|| crate::host_screens_sub5::page(g, pic))) {
			*lock() = None; // [b27 P2g] the front end's modern title took the frame
			return;
		}
		// [b73 C] R3-CHALLENGE-SAVE: the Challenge Save screen after the end of the game runs with no world the engine draws (the level
		// word already names the next level, native refuses the core in RAM: `cam` None), so the `world` branch below never reached it.
		if !refused && !world && crate::host_screens_sub::challenge(g, pic) {
			*lock() = None;
			return;
		}
		if !refused && style.pc_row() && classic_page(g, pic) { return; }
		// [b73 M] Also without the world while the picture is the pause's (the page over black; host/screens.rs `guard`).
		// [UI-M]
		if !refused && (world || pause_root::owned_picture(pic)
			|| (style.modern() && pause_root::draw::enabled() && crate::p2k_box::picture(pic))) {
			if crate::host_screens_sub::page(g, pic) {
				*lock() = None; // [b23 P1] the Options list took the frame: the root's hits are stale
				return;
			}
			if root_page(g, pic) {
				return;
			}
		}
		*lock() = None;
		let label = !crate::ps2_view::on() && (modern_open::options_up() || (style == crate::modern2_style::Style::Original && modern_open::door_up()));
		if label && !refused {
			g.ui_gpu.set_scene(modern_label::prims(g.win_size(), look())); // valid for the next draw only
		} else if !refused && !pause_root::paused() {
			crate::cue_keys::show(g,pic);
		}
		return;
	}
	*lock() = None;
	// The game thread's merged pad of the newest field (before the door ate it): the page reads it like the game would.
	let (b, s) = modern_open::page_pad();
	let asking = crate::qm_ask::pad(b); // [b31 QM]
	let pad = (!asking).then(|| menu_host::pad_sample(b, s));
	if !was_open {
		// A request while the UI pipes are refused opens nothing (the door is shut then too).
		if let Some(tab) = request.filter(|_| !refused) {
			menu_host::open(modern_open::take_front(), tab, pad);
		}
	}
	// Valid while the retail Options page stays up under it (the game gets a neutral pad, so it does).
	let Some(prims) = menu_host::step(g.win_size(), pad, (modern_open::door_up() || menu_host::from_title()) && !refused) else {
		// [b21 M] The page closed this frame (Triangle / Esc / Back): the root is drawn in the same frame, never the retail one.
		if !refused && style.pc_row() && classic_page(g,pic) { return; }
		if !refused && (world || pause_root::owned_picture(pic)) {
			let _ = crate::host_screens_sub::page(g, pic) || root_page(g, pic);
		} else if !refused {
			Owner::Title.draw(|| crate::host_screens_sub5::page(g, pic));
		}
		return;
	}; // [b20 U] or the pause root
	let mut prims = prims;
	if let Some(q) = crate::qm_ask::prims(g.win_size()) {
		prims.extend(q); // [b31 QM] the Quit to Desktop box over the page
	}
	g.ui_gpu.set_scene(prims); // valid for the next draw only: every frame while the page is up
	if (world && menu_host::hides_retail()) || menu_host::hides_title_menu() { // [b29 T] over the title the retail menu picture is left out too
		g.hud.retain(|q| q.tex != RETAIL_OV_TEX && q.tex != RETAIL_HD_TEX);
	}
}

/// [b20 U] The Modern 2.0 pause root as drawn last frame (its hits).
struct Shown {
	screen: PageScreen,
	layout: PageLayout,
	win: (u32, u32),
	hover: Option<usize>,
	cards: bool,
	cur: usize,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Shown>> {
	SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn look() -> Look {
	let kb = if crate::kbm_prompts::enabled() { crate::kbm_prompts::keyboard_in_use() } else { KEYBOARD.load(Relaxed) }; // [b30 MK] one device verdict for the hint bars and the prompts (pad until a key / mouse input; real pad input flips back)
	let device = if kb { ui::Device::Keyboard } else { ui::Device::Pad };
	Look { lang: crate::l10n::lang(), device, glyphs: ui::GlyphSet::from_index(crate::pc_prompts::style()) }
}

/// [b20 U] The root page's hint device: the keyboard after a key / mouse event, the pad after a pad change with no key event in the
/// last `KEY_QUIET` (a bound key also changes the merged pad word).
static KEYBOARD: AtomicBool = AtomicBool::new(true);
static LAST_KEY: Mutex<Option<std::time::Instant>> = Mutex::new(None);
static LAST_PAD: AtomicU64 = AtomicU64::new(0);
const KEY_QUIET: std::time::Duration = std::time::Duration::from_millis(150);

fn device_event(event: &WindowEvent) {
	if matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. }) {
		KEYBOARD.store(true, Relaxed);
		*LAST_KEY.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
	}
}

pub(crate) fn device_frame() {
	let (b, _) = modern_open::page_pad();
	if LAST_PAD.swap(b as u64, Relaxed) != b as u64 && b != 0 {
		let quiet = LAST_KEY.lock().unwrap_or_else(|e| e.into_inner()).is_none_or(|t| t.elapsed() >= KEY_QUIET);
		if quiet {
			KEYBOARD.store(false, Relaxed);
		}
	}
}

/// [b20 U] Draws the Modern 2.0 pause root over a picture it owns (Modern style; [b21 M] by the picture's field `pic`: from the
/// opening dim to the trailing dim after the close, and while the root hands over to a sub page). The retail pause drawing (the menu
/// overlay) is left out of every owned picture: the newest facts draw the page, else the page drawn last (the game thread is a field
/// ahead at the close). The host holds the last complete page across reader gaps. True = the frame is the root's.
fn classic_page(g: &mut Gpu, pic: u64) -> bool {
	if !pause_root::up() || !pause_root::owned_picture(pic) { return false; }
	let Some((f,false)) = pause_root::screen_facts() else { return false };
	let Some(rect) = g.hud.iter().find(|q| q.tex==RETAIL_OV_TEX).map(|q| q.rect) else { return false };
	device_frame();
	let win = g.win_size();
	// The overlay's rect is in pixels of the drawn picture, which an upscaler or the render scale makes smaller than the window.
	let drawn = if rac_engine::devtune::f32("classic_rect", 1.) > 0.5 { (g.config.width, g.config.height) } else { win };
	let (screen,layout,prims) = classic_pause::page(&f,look(),drawn,rect);
	g.ui_gpu.set_scene(prims);
	let mut s = lock();
	let hover = s.as_ref().and_then(|s| s.hover);
	*s = Some(Shown { screen, layout, win, hover, cards:false, cur:f.cur });
	drop(s);
	ui_feed();
	true
}

fn root_page(g: &mut Gpu, pic: u64) -> bool {
	if !crate::modern2_style::style().modern() || !pause_root::owned_picture(pic) {
		*lock() = None;
		return false;
	}
	device_frame();
	let mut s = lock();
	let challenge = crate::c09_menu::challenge(pic);
    let Some((f, asking, question)) = challenge.as_ref()
        .map(|c| (c.root.clone(), c.question.is_some(), None))
        .or_else(||crate::retail_ui::pages::root(pic))
        .or_else(pause_root::root_dialog) else {
		*s = None; // a held picture must not accept stale mouse actions
		// [b73 M2, R3-ESC] The opening dims (and a first root before its widget is read): the page's empty frame from the first
		// owned field, never the bare world with the HUD left out (engine `page_hold::opening_prims`, at most OPENING_MAX fields).
		let mut op = OPENING.lock().unwrap_or_else(|e| e.into_inner());
		let (drew, since) = (op.0, *op.1.get_or_insert(pic));
		if !drew && pic >= since && pic - since <= rac_engine::ui::page_hold::OPENING_MAX {
			if !crate::retail_ui::locked(pic) {commit_page(g, rac_engine::ui::page_hold::opening_prims());}
		}
		return true;
	};
	// An automatic Battle Missions push briefly exposes its parent
    // before the child initializes. Keep the cockpit through that edge.
    if crate::retail_ui::locked(pic) && !asking && f.rows.first().is_some_and(|r|r.text==0x1663)
        && f.rows.get(f.cur).is_some_and(|r|r.text==0x174)
        && crate::retail_ui::pages::root(pic.saturating_sub(2)).is_none()
        && !recent_pause(pic) {
        *s=None;
        return true;
    }
    OPENING.lock().unwrap_or_else(|e| e.into_inner()).0 = true;
	let hover = s.as_ref().filter(|s| !s.cards && !asking).and_then(|s| s.hover);
	let style = look();
	let asking = asking || (crate::retail_ui::locked(pic)
        && f.rows.first().is_some_and(|r|r.text==0x1663)
        && crate::retail_ui::pages::question(pic));
    let mut screen = modern2_pause::page(&f, style);
	if asking {
		let line = ["End challenge?", "Terminer le défi ?", "Herausforderung beenden?", "¿Terminar el desafío?", "Terminare la sfida?"];
		let mut dialog = crate::modern2_optlist_page::dialog(style.lang, &line);
		if let Some(q) = question.filter(|_|!crate::retail_ui::locked(pic)) { dialog.lines = vec![q]; }
		if pause_root::draw::enabled() { crate::p2k_box::physical_buttons(&mut dialog, &[0x40, 0x10]); }
		screen.dialog = Some(dialog);
        if let (Some(d),Some(q))=(screen.dialog.as_mut(),challenge.as_ref().and_then(|c|c.question.as_ref())) {
            if !crate::retail_ui::locked(pic) {d.lines=vec![q[0].clone()];}
            for (b,t) in d.buttons.iter_mut().zip(&q[1..]) {b.text=t.clone();}
        }
		screen.hints.clear();
		for tab in &mut screen.menu { tab.live = false; }
	}
	let cards = !asking && ach::is_open() && ach::hosted();
	let (mut layout, mut prims) = if let Some(view) = cards.then(ach::list_view).flatten() {
		let (focus, first) = ach::cursor();
		let (page, built) = ach_page::screen(screen, style.lang, &view, focus, first);
		screen = page;
		let (layout, prims) = page_draw::frame(&screen, &FontMeasure);
		crate::achievement_icons::register();
		let prims = ach_page::with_ach(prims, &layout, &built, Some(crate::achievement_icons::id));
		ach_page::note_built(&built);
		(layout, prims)
	} else {
		ach_page::note_built_none();
		page_draw::frame(&screen, &FontMeasure)
	};
	if prims.is_empty() {
		*s = None;
		return true;
	}
	if crate::orbit::enabled() {
		if !cards && !asking {crate::orbit::root(g,&screen,&mut layout,&mut prims);}
		else {crate::orbit::branch(g,2,&screen,&mut layout,&mut prims);}
	}
    if !cards && challenge.is_some() {
        crate::c09_menu::root_trim(&mut prims,layout.dialog.as_ref().map(|d|d.rect));
    }
    commit_page(g, prims); // valid for the next draw only: every frame while the root is up
	*s = Some(Shown { cur: f.cur, screen, layout, win: g.win_size(), hover, cards });
	drop(s);
	ui_feed();
	true
}

/// The root page's widget under a window point.
fn hit(s: &Shown, x: f32, y: f32) -> PageHit {
	let (dx, dy) = Scale::fit(s.win.0, s.win.1).to_design(x, y);
	s.layout.hit(&s.screen, dx, dy)
}

/// [b20 U] The window's events while the Modern 2.0 root is up (the PC page is down): hover moves the game's cursor, a click picks
/// (the PC Options tab / hint opens the PC page), a right click or the Back hint backs out, Backspace opens the PC page. Keys and
/// the pad otherwise reach the game (its own root code moves the cursor). True = the event is the page's.
fn root_event(ui_pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	let mut g = lock();
	let Some(s) = g.as_mut() else { return false };
	match event {
		WindowEvent::CursorMoved { position, .. } => {
			root_move(s, position.x as f32, position.y as f32);
			false
		}
		WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => {
			let Some((x, y)) = ui_pos else { return true };
			root_press(s, *button == MouseButton::Left, *button == MouseButton::Right, x, y);
			true // a click on the page never reaches the game (the left button is the game's Fire / Circle)
		}
		WindowEvent::MouseWheel { delta, .. } if s.cards => ach_page::wheel(match delta {
			MouseScrollDelta::LineDelta(_, y) => *y,
			MouseScrollDelta::PixelDelta(p) => p.y as f32 / crate::pc_controls::WHEEL_PX,
		}),
		WindowEvent::KeyboardInput { event, .. } if !s.cards && s.screen.dialog.is_none() && event.physical_key == PhysicalKey::Code(KeyCode::Backspace) => {
			if event.state == ElementState::Pressed && !event.repeat {
				modern_open::request_open();
			}
			event.state == ElementState::Pressed
		}
		_ => false,
	}
}

/// The mouse at window point (x, y) over the root page: a live retail row moves the game's cursor there (once per row), the PC tab
/// is highlighted.
fn root_move(s: &mut Shown, x: f32, y: f32) {
	if s.screen.dialog.is_some() { return; }
	if s.cards || ach::is_open() {
		if s.cards { ach_page::hover(hit(s, x, y)); }
		return;
	}
	match hit(s, x, y) {
		PageHit::Menu(i) if s.screen.menu.get(i).is_some_and(|m| m.live) => {
			if s.hover != Some(i) {
				s.hover = Some(i);
				pause_root::request(Some(i), false, false);
			}
		}
		_ => s.hover = None,
	}
}

/// A press at window point (x, y) over the root page.
fn root_press(s: &Shown, left: bool, right: bool, x: f32, y: f32) {
	if s.cards || ach::is_open() {
		if s.cards { ach_page::click(left, right, hit(s, x, y)); }
		return;
	}
	if s.screen.dialog.is_some() {
		match hit(s, x, y) {
			PageHit::Button(i) if left => pause_root::answer(i == 0),
			_ if right => pause_root::answer(false),
			_ => {}
		}
		return;
	}
	let (dx, dy) = Scale::fit(s.win.0, s.win.1).to_design(x, y);
	if left && crate::hero_tree::press_root(dx, dy) {
		return;
	}
	match hit(s, x, y) {
		PageHit::Menu(i) if left && s.screen.menu.get(i).is_some_and(|m| m.live) => pause_root::request(Some(i), true, false),
		PageHit::Hint(HintKind::Reset) if left => modern_open::request_open(),
		PageHit::Hint(HintKind::Change) if left => pause_root::request(Some(s.cur), true, false),
		PageHit::Hint(HintKind::Back) if left => pause_root::request(None, false, true),
		_ if right => pause_root::request(None, false, true),
		_ => {}
	}
}

/// [b20 U] Test feed for hidden runs (they get no window input): `RAC3_UI_FEED="F:move:X,Y;F:click:X,Y;F:right"` (game field F,
/// window pixels), each step done once on the first display frame from field F while the Modern 2.0 root page is up.
pub(crate) fn ui_feed() {
	static FEED: std::sync::OnceLock<Mutex<Vec<(u64, String)>>> = std::sync::OnceLock::new();
	let feed = FEED.get_or_init(|| Mutex::new(std::env::var("RAC3_UI_FEED").map(|v| parse_ui_feed(&v)).unwrap_or_default()));
	let mut f = feed.lock().unwrap_or_else(|e| e.into_inner());
	if f.is_empty() {
		return;
	}
	let now = pause_root::field_now();
	while f.first().is_some_and(|(at, _)| *at <= now) {
		let mut g = lock();
		let sub = crate::host_screens_sub::shown();
		let Some(s) = g.as_mut().filter(|_| !sub) else {
			// [b23 P1] The Options list page takes the step while it is the page shown.
			if sub {
				let (_, step) = f.remove(0);
				let ok = crate::host_screens_sub::feed_step(&step);
				eprintln!("rac3: ui feed {step} at field {now} (options page{})", if ok { "" } else { ": not known" });
				continue;
			}
			return;
		};
		let (_, step) = f.remove(0);
		let xy = |t: &str| t.split_once(',').and_then(|(x, y)| Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?)));
		match step.split_once(':') {
			Some(("move", t)) => xy(t).into_iter().for_each(|(x, y)| root_move(s, x, y)),
			Some(("click", t)) => xy(t).into_iter().for_each(|(x, y)| {
				root_move(s, x, y);
				root_press(s, true, false, x, y)
			}),
			Some(("wheel", ticks)) if s.cards => {
				if let Ok(n) = ticks.parse::<i8>() {
					for _ in 0..n.unsigned_abs() { ach_page::wheel(n.signum() as f32); }
					eprintln!("rac3: achievement cursor {:?} after {n} wheel ticks", ach::cursor());
				}
			}
			_ if step == "right" => root_press(s, false, true, 0.0, 0.0),
			_ => eprintln!("rac3: RAC3_UI_FEED: step '{step}' not known"),
		}
		eprintln!("rac3: ui feed {step} at field {now}");
	}
}

/// "F:step;..." sorted by field (a bad entry is dropped with a log line).
fn parse_ui_feed(v: &str) -> Vec<(u64, String)> {
	let mut out: Vec<(u64, String)> = v
		.split(|c| c == ';' || c == '|') // '|' too: our own tool -Extra splits its own list on ';'
		.filter(|e| !e.trim().is_empty())
		.filter_map(|e| {
			let r = e.trim().split_once(':').and_then(|(f, rest)| Some((f.trim().parse().ok()?, rest.trim().to_string())));
			if r.is_none() {
				eprintln!("rac3: RAC3_UI_FEED entry '{e}' dropped");
			}
			r
		})
		.collect();
	out.sort_by_key(|e| e.0);
	out
}

fn map_button(b: MouseButton) -> Option<UiButton> {
	match b {
		MouseButton::Left => Some(UiButton::Left),
		MouseButton::Right => Some(UiButton::Right),
		MouseButton::Middle => Some(UiButton::Middle),
		_ => None,
	}
}

/// Called first in `window_event`. True = the event is the page's alone (the game never sees it). Presses go to the page while it
/// is up; key and button RELEASES always go on, so nothing stays held in the game. With the page down, a left click on the "PC
/// OPTIONS" entry (cursor free, retail Options page up) opens it and is eaten. `ui_pos`: the App's last cursor position.
pub fn menu_event(ui_pos: &mut Option<(f32, f32)>, win: (u32, u32), cursor_free: bool, event: &WindowEvent) -> bool {
	// [b16 K] A Controls-tab capture takes the next key / button / notch (pc_controls.rs).
	// [b31 QM] Quit to Desktop asks first: the box takes every press while it is up; on the title the Quit box answers to Y too.
	if crate::qm_ask::event(*ui_pos, event) || title_y(event) {
		return true;
	}
	if crate::pc_controls::event(event) {
		return true;
	}
	if let WindowEvent::CursorMoved { position, .. } = event {
		*ui_pos = Some((position.x as f32, position.y as f32));
	}
	device_event(event);
    if crate::pc_save::event(*ui_pos,win,event) { return true; }
	if !ui::is_open() {
		if crate::retail_ui::screens::click(*ui_pos, win, event) { return true; }
		if let Some(taken) = crate::story_menu::card::event(*ui_pos,event) { return taken; }
		match owner::current() {
			Owner::Card => return false,
			Owner::Story => return crate::story_menu::shown() && crate::story_menu::event(*ui_pos, event),
			Owner::Comic => return crate::comic_pause::shown() && crate::comic_pause::event(*ui_pos, event),
			Owner::Other => if root_event(*ui_pos, event) { return true; },
			_ => return crate::host_screens_sub::event(*ui_pos, event),
		}
		if let WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } = event {
			return entry_click(*ui_pos, win, cursor_free);
		}
		return false;
	}
	match event {
		WindowEvent::KeyboardInput { event, .. } => match event.physical_key {
			PhysicalKey::Code(k) => menu_host::key(k, event.state == ElementState::Pressed, event.repeat),
			_ => false,
		},
		WindowEvent::CursorMoved { position, .. } => menu_host::page_mouse(MouseEvent::Move { x: position.x as f32, y: position.y as f32 }),
		WindowEvent::MouseInput { state, button, .. } => {
			// The right button is Back wherever the cursor is, also before the window saw a cursor move.
			let Some(b) = map_button(*button) else { return false };
			let Some((x, y)) = ui_pos.or((b == UiButton::Right).then_some((0.0, 0.0))) else { return false };
			if *state == ElementState::Pressed {
				menu_host::page_mouse(MouseEvent::Down { button: b, x, y })
			} else {
				menu_host::page_mouse(MouseEvent::Up { button: b });
				false
			}
		}
		WindowEvent::MouseWheel { delta, .. } => menu_host::page_mouse(MouseEvent::Wheel {
			lines: match delta {
				MouseScrollDelta::LineDelta(_, y) => *y,
				MouseScrollDelta::PixelDelta(p) => p.y as f32 / crate::pc_controls::WHEEL_PX,
			},
		}),
		WindowEvent::Focused(false) => {
			menu_host::lose_focus();
			false
		}
		_ => false,
	}
}

/// A left press with the page down: on the entry it opens the page (true = eaten). [b17 F, RV16 C m4] Any other left press while
/// the cursor is free on the retail Options page is eaten too: the retail rows take no mouse yet, and the left button is Fire
/// (Circle) in the game's table, which would act on the page instead of a row pick. Releases always pass (menu_event).
fn entry_click(pos: Option<(f32, f32)>, win: (u32, u32), cursor_free: bool) -> bool {
	entry_press(pos, win, cursor_free, modern_open::door_up()) // [b20 U] the Original root's label too
}

/// `entry_click` with the Options page state given (tests). Opens on the label; eats every press while the page is up.
fn entry_press(pos: Option<(f32, f32)>, win: (u32, u32), cursor_free: bool, options_up: bool) -> bool {
	if !(cursor_free && options_up) {
		return false;
	}
	if pos.is_some_and(|(x, y)| modern_label::hit(win, x, y)) {
		modern_open::request_open();
	}
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn ui_feed_parses_sorted_and_drops_bad_entries() {
		let f = parse_ui_feed("120:click:960,40; bad ;60:move:10,20;;200:right");
		assert_eq!(f, vec![(60, "move:10,20".to_string()), (120, "click:960,40".to_string()), (200, "right".to_string())]);
	}

	#[test]
	fn click_off_the_options_page_is_the_games() {
		// The retail Options page is not up in a unit test (no field ran): never eaten.
		let win = (1920, 1080);
		let c = (960.0, modern_label::HINT_Y * 1080.0);
		assert!(!entry_click(Some(c), win, true));
		assert!(!entry_click(None, win, true));
		assert!(!entry_click(Some(c), win, false));
	}

	/// [b17 F, RV16 C m4] On the retail Options page with a free cursor every left press is eaten (off the label too); a held
	/// cursor or another page leaves it to the game.
	#[test]
	fn presses_on_the_options_page_are_eaten() {
		let win = (1920, 1080);
		let label = (960.0, modern_label::HINT_Y * 1080.0);
		assert!(entry_press(Some(label), win, true, true));
		assert!(entry_press(Some((100.0, 100.0)), win, true, true), "off the label: eaten, not Circle");
		assert!(entry_press(None, win, true, true));
		assert!(!entry_press(Some((100.0, 100.0)), win, false, true), "cursor held: the game's");
		assert!(!entry_press(Some(label), win, true, false), "no Options page: the game's");
	}
}

/// [b31 QM] The title's Quit box is up and Y was pressed: Yes (the box's Enter / Esc come through the key-bound pad).
fn title_y(event: &WindowEvent) -> bool {
	let WindowEvent::KeyboardInput { event, .. } = event else { return false };
	let asking = crate::modern2_title::facts().is_some_and(|f| f.ask);
	if !asking || event.state != ElementState::Pressed || event.repeat || event.physical_key != PhysicalKey::Code(winit::keyboard::KeyCode::KeyY) {
		return false;
	}
	crate::modern2_title::request(crate::modern2_title::Req::Answer(true));
	true
}

// Commit a complete replacement in one operation. During an unrecognized
// transition the original picture must still be usable.
pub fn commit_page(g: &mut Gpu, prims: Vec<rac_engine::ui::prim::Prim>) {
	if !prims.is_empty() {
		g.hud.retain(|q| q.tex != RETAIL_OV_TEX && q.tex != RETAIL_HD_TEX);
		g.ui_gpu.set_scene(prims);
	}
}

static PAUSE_PRESS:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
pub(crate) fn pause_press(pic:u64){PAUSE_PRESS.store(pic,std::sync::atomic::Ordering::Relaxed);}
fn recent_pause(pic:u64)->bool {
    let press=PAUSE_PRESS.load(std::sync::atomic::Ordering::Relaxed);
    press!=0 && pic.abs_diff(press)<12
}
