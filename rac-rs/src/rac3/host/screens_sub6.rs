//! [PC] [b28 P2i] Window side of the Modern 2.0 Moves and Skill Points pages (twin of host/screens_sub4.rs; game side modern2_sp.rs,
//! builder modern2_sp_page.rs). Draws over a picture it owns (the retail drawing is left out). Mouse: hover on a Moves card walks the
//! retail cursor to it (Skill Points: the window rows 0..4 only), a right click / the Back hint backs out (Triangle). [b28 P2j] A tab click backs out to the root and opens that tab
//! (Req::Tab); a click on a Cinematics / Movies row also picks it, on Skins / Cheats / Skill Points / Help Log it only walks the cursor. `RAC3_UI_FEED` steps work here too.
use crate::host_screens::{device_frame, look};
use crate::modern2_sp::{self as sp, Kind, Req};
use crate::modern2_sp_page as spp;
use crate::pause_root;
use rac_engine::ui::font::FontMeasure;
use rac_engine::ui::kit::data::HintKind;
use rac_engine::ui::kit::page::{PageHit, PageLayout, PageScreen};
use rac_engine::ui::kit::{page_draw, Scale};
use rac_engine::viewer::Gpu;
use std::sync::Mutex;
use winit::event::{ElementState, MouseButton, WindowEvent};

struct Shown {
	screen: PageScreen,
	layout: PageLayout,
	win: (u32, u32),
	hover: Option<usize>,
	wheel_lines: f64,
	kind: Kind,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Shown>> {
	SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Draws the page when picture `pic` is Moves' or Skill Points' (true = the frame is the page's, even with nothing to draw yet).
pub fn page(g: &mut Gpu, pic: u64) -> bool {
	let stamped=crate::retail_ui::pages::special(pic);
	if (stamped.is_none() && !sp::picture(pic)) || !crate::modern2_style::style().modern() {
		*lock() = None;
		return crate::p2k_box::page(g, pic); // [b30 P2k] the in-world message box
	}
	device_frame();
	let mut s = lock();
	let root=crate::retail_ui::pages::root(pic).map(|p|p.0).or_else(pause_root::facts);
	let built = root.zip(stamped.or_else(sp::facts));
	let Some((root, f)) = built else {
		*s = None; // host/pause_hold.rs keeps the picture only, never stale hits
		return true;
	};
	// Model rendering precedes the UI. Cut out the same viewport in both
	// the shell and the detail panel only after a real model is available.
	let orbit_skin = crate::orbit::enabled() && f.kind == Kind::Skins && f.model.is_some();
	let ready = orbit_skin || f.kind == Kind::Skins && f.model.is_some_and(|class|
		crate::modern2_vendor_page::turntable(g, class, spp::skin_rect()));
	let b = spp::page(&root, &f, look(), ready);
	let (mut layout, mut prims) = page_draw::frame(&b.screen, &FontMeasure);
	if ready && !orbit_skin {
		rac_engine::vendor_page::cut_scrim(&mut prims, layout.scrim(), spp::skin_rect());
	}
    if crate::orbit::enabled(){
        let mut more=b.prims;
        let mut p=rac_engine::ui::orbit::Page::new(60+f.kind as u32);
        let photo=f.orbit_still.and_then(|id|{
            crate::modern2_vendor_page::prepare(std::iter::once(id));
            let key=rac_engine::vendor_page::profile_id(id);
            rac_engine::ui::images::has(key).then_some(key)
        });
        let photo = crate::orbit_c13::show_photo(&f).or(photo);
        crate::orbit::branches::special(&mut p,&mut more,&f,photo);
        prims.extend(more);
        rac_engine::ui::orbit::paint::branch(&b.screen,&mut layout,&mut prims);
        g.ui_gpu.orbit.show(p);
    }else{prims.extend(b.prims);}
	let previous = s.as_ref().filter(|k| k.kind == f.kind);
	let hover = previous.and_then(|k| k.hover);
	let wheel_lines = previous.map_or(0.0, |k| k.wheel_lines);
	crate::host_screens::commit_page(g, prims);
	*s = Some(Shown { screen: b.screen, layout, win: g.win_size(), hover, wheel_lines, kind: f.kind });
	drop(s);
	crate::host_screens::ui_feed();
	true
}

fn design(s: &Shown, x: f32, y: f32) -> (f32, f32) {
	Scale::fit(s.win.0, s.win.1).to_design(x, y)
}

/// The list row under the design point (None: not on a card, or a row the retail cursor cannot be walked to).
fn row_at(dx: f32, dy: f32) -> Option<usize> {
	let f = sp::facts()?;
	let top = spp::top_of(f.cur, f.names.len());
	let slot = (0..spp::SHOWN).find(|&i| {
		let r = spp::card(i);
		dx >= r.x && dx <= r.x + r.w && dy >= r.y && dy <= r.y + r.h
	})?;
	let i = top + slot;
	(i < f.names.len()).then_some(i)
}

fn move_to(s: &mut Shown, x: f32, y: f32) {
	let (dx, dy) = design(s, x, y);
	match row_at(dx, dy) {
		Some(i) => {
			if s.hover != Some(i) {
				s.hover = Some(i);
				sp::request(Req::Row(i));
			}
		}
		None => s.hover = None,
	}
}

fn press(s: &Shown, left: bool, right: bool, x: f32, y: f32) {
	let (dx, dy) = design(s, x, y);
	match s.layout.hit(&s.screen, dx, dy) {
		PageHit::Hint(HintKind::Change) if left => {
			if let Some(f) = sp::facts().filter(|f| f.kind.click_picks()) { sp::request(Req::Pick(f.cur)); }
		}
		PageHit::Hint(HintKind::Reset) if left => crate::modern_open::request_open(),
		PageHit::Hint(HintKind::Back) if left => sp::request(Req::Back),
		PageHit::Menu(i) if left && s.screen.menu.get(i).is_some_and(|m| m.live && !m.selected) => sp::request(Req::Tab(i)),
		_ if left => row_at(dx, dy).into_iter().for_each(|i| sp::request(Req::Pick(i))),
		_ if right => sp::request(Req::Back),
		_ => {}
	}
}

/// The window's events while the page is up. True = the page's (a click never reaches the game).
pub fn event(ui_pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	let mut g = lock();
	let Some(s) = g.as_mut() else { return crate::p2k_box::event(ui_pos, event) };
	match event {
		WindowEvent::CursorMoved { position, .. } => {
			move_to(s, position.x as f32, position.y as f32);
			false
		}
		WindowEvent::MouseWheel { delta, .. } => {
			if let Some(f) = sp::facts().filter(|f| f.kind == s.kind) {
				if let Some(i) = crate::host_screens_sub4::scroll_row(&mut s.wheel_lines, delta, f.cur, f.names.len()) {
					s.hover = None;
					sp::request(Req::Row(i));
				}
			}
			true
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
	lock().is_some() || crate::p2k_box::shown()
}
