//! [PC] [b27 P2g] Window side of the Modern 2.0 title screen (game side modern2_title.rs, builder modern2_title_page.rs; twin of
//! host/screens_sub4.rs). Draws over the front end's picture (the retail menu drawing is left out); the mouse: hover selects a row,
//! left click picks it, in the Quit box a click on a button answers (a click anywhere else = No), right click = No.
//! [b33 NM1] The native Load game / New game slot page (nm1_slots_page.rs) is drawn here too: hover / click a card, right click = Back,
//! in its overwrite question button 0 = Yes.
use crate::host_screens::{device_frame, look};
use crate::modern2_title::{self as ti, Req};
use crate::modern2_title_page as tp;
use rac_engine::ui::font::FontMeasure;
use rac_engine::ui::kit::page::{PageHit, PageLayout, PageScreen};
use rac_engine::ui::kit::{page_draw, Scale};
use rac_engine::viewer::targets::{RETAIL_HD_TEX, RETAIL_OV_TEX};
use rac_engine::viewer::Gpu;
use std::sync::Mutex;
use winit::event::{ElementState, MouseButton, WindowEvent};

struct Shown {
	options: bool,
	screen: PageScreen,
	layout: PageLayout,
	win: (u32, u32),
	hover: Option<usize>,
	/// [b33 NM1] the slot page is shown (its dialog's Yes is button 0; the Quit box's is 1)
	slots: bool,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);
/// [P91] The slot list is awaited under the title: a right click is Back there too.
static WAITS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn lock() -> std::sync::MutexGuard<'static, Option<Shown>> {
	SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Draws the title when picture `pic` is its (true = the frame is the title's). Called with no world (the front end).
pub fn page(g: &mut Gpu, pic: u64) -> bool {
	WAITS.store(false, std::sync::atomic::Ordering::Relaxed);
	if !crate::modern2_style::style().modern() || !ti::picture(pic) {
		*lock() = None;
		return false;
	}
	static ONCE: std::sync::Once = std::sync::Once::new();
	ONCE.call_once(|| if std::env::var_os("RAC3_LOG").is_some() { eprintln!("rac3: title: modern page drawn (pic {pic})") });
	let bg = ti::bg_on(); // [b32 TB] the GS picture holds the 3D background alone (the menu is cut from it): it stays
	g.hud.retain(|q| (bg || q.tex != RETAIL_OV_TEX) && q.tex != RETAIL_HD_TEX);
	device_frame();
	let mut s = lock();
	let Some(f) = ti::facts() else {
		if let Some(k) = s.as_mut() {
			let (layout, prims) = page_draw::frame(&k.screen, &FontMeasure);
			(k.layout, k.win) = (layout, g.win_size());
			g.ui_gpu.set_scene(prims);
		}
		return true;
	};
	if let Some(v) = &f.slots {
        use crate::nm1_slots::Phase;
        if v.phase == Phase::Wait || (v.phase == Phase::Pick && v.slots.len() < 4) {
            // Keep the title visible until every slot can be drawn. Input still belongs to PAL.
            let (_,prims) = page_draw::frame(&tp::page(&f,look()), &FontMeasure);
            g.ui_gpu.set_scene(prims);
            *s = None;
            WAITS.store(true, std::sync::atomic::Ordering::Relaxed);
            return true;
        }
        // [P91] A new game too: the slot page stood still for about 4 s, after the first film once more.
        if v.phase == Phase::Busy {
            *s = None;
            crate::pc_save::loading(g,pic);
            return true;
        }
    }
	crate::nm1_slots::offer(f.slots.as_ref().map_or(0, |v| v.quest)); // [P91] a Yes counts once this picture was presented (host.rs)
    let slots = f.slots.is_some();
	let options = f.options.is_some();
	let screen = match (&f.slots, &f.options) {
		(_, Some(v)) => crate::nm1_options::page(v, look()),
		(Some(v), _) => crate::nm1_slots_page::page(v, look()),
		_ => tp::page(&f, look()),
	};
	let (layout, mut prims) = page_draw::frame(&screen, &FontMeasure);
	if crate::orbit::enabled() {
		use rac_engine::ui::orbit::{Page,paint,pages};
		let mut p=Page::new(70);
		paint::adapt(&mut prims);
		if !slots && !options && screen.dialog.is_none(){
			crate::orbit::front::title(g, f.sel, &mut prims, &mut p); // [P86 UI] the sign RAC-RS 3
        }else if slots && screen.dialog.is_none(){
            pages::front_slots(&mut prims,&mut p);
		}
		g.ui_gpu.orbit.show(p);
	}
	let hover = s.as_ref().filter(|k| k.options == options && k.slots == slots).and_then(|k| k.hover);
	g.ui_gpu.set_scene(prims);
	*s = Some(Shown { screen, layout, win: g.win_size(), hover, slots, options });
	drop(s);
	crate::host_screens::ui_feed();
	true
}

fn design(s: &Shown, x: f32, y: f32) -> (f32, f32) {
	Scale::fit(s.win.0, s.win.1).to_design(x, y)
}

fn move_to(s: &mut Shown, x: f32, y: f32) {
	let (dx, dy) = design(s, x, y);
	match s.layout.hit(&s.screen, dx, dy) {
		PageHit::Menu(i) | PageHit::Item(i) if i < tp::ROWS.len() && s.screen.dialog.is_none() => {
			if s.hover != Some(i) {
				s.hover = Some(i);
				ti::request(Req::Row(i, false));
			}
		}
		_ => s.hover = None,
	}
}

fn press(s: &Shown, left: bool, right: bool, x: f32, y: f32) {
	let (dx, dy) = design(s, x, y);
	if s.screen.dialog.is_some() {
		match s.layout.hit(&s.screen, dx, dy) {
			PageHit::Button(b) if left && b == (if s.slots { 0 } else { 1 }) => ti::request(Req::Answer(true)),
			_ if left || right => ti::request(Req::Answer(false)),
			_ => {}
		}
		return;
	}
	match s.layout.hit(&s.screen, dx, dy) {
		PageHit::Menu(i) | PageHit::Item(i) if left && i < tp::ROWS.len() => ti::request(Req::Row(i, true)),
		PageHit::Hint(rac_engine::ui::kit::HintKind::Change) if left && s.options => {
			if let Some(v) = ti::facts().and_then(|f| f.options) { ti::request(Req::Row(v.cur, true)); }
		}
		PageHit::Hint(rac_engine::ui::kit::HintKind::Back) if left && (s.slots || s.options) => ti::request(Req::Back),
		_ if right && (s.slots || s.options) => ti::request(Req::Back),
		_ => {}
	}
}

/// The window's events while the page is up. True = the page's (a click never reaches the game).
pub fn event(ui_pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	crate::orbit::front::event(event);
	let mut g = lock();
	let Some(s) = g.as_mut() else {
		let back = WAITS.load(std::sync::atomic::Ordering::Relaxed) && matches!(event, WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. });
		if back {
			ti::request(Req::Back);
		}
		return back;
	};
	match event {
		WindowEvent::CursorMoved { position, .. } => {
			move_to(s, position.x as f32, position.y as f32);
			false
		}
		WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => {
			let Some((x, y)) = ui_pos else { return true };
			press(s, *button == MouseButton::Left, *button == MouseButton::Right, x, y);
			true
		}
		_ => false,
	}
}

/// `RAC3_UI_FEED` steps ("F:move:X,Y", "F:click:X,Y", "F:right") while this page is up; true = the step was taken.
pub fn feed_step(step: &str) -> bool {
	let mut g = lock();
	let Some(s) = g.as_mut() else { return false };
	let xy = |t: &str| t.split_once(',').and_then(|(x, y)| Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?)));
	match step.split_once(':') {
		Some(("move", t)) => xy(t).into_iter().for_each(|(x, y)| move_to(s, x, y)),
		Some(("click", t)) => xy(t).into_iter().for_each(|(x, y)| {
			move_to(s, x, y);
			press(s, true, false, x, y)
		}),
		_ if step == "right" => press(s, false, true, 0.0, 0.0),
		_ => return false,
	}
	true
}

pub fn shown() -> bool {
	lock().is_some()
}
