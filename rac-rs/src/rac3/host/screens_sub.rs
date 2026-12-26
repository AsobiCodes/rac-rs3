//! [PC] [b23 P1] Window side of the Modern 2.0 Options list (the twin of host/screens.rs `root_page`; game side modern2_optlist.rs, builder
//! modern2_optlist_page.rs): draws the page over a picture it owns (the retail pause drawing is left out), and turns the mouse into
//! requests: hover walks the retail cursor (once per row), a left click on a row picks it (Quit asks first), on a tab goes back to the
//! root and picks that row, on the box's buttons answers it; a right click / the Back hint backs out. Keys and the pad reach the game.
//! Test feed: RAC3_UI_FEED works here too (host_screens `ui_feed` calls `feed`).
use crate::host_screens::{device_frame, look};
use crate::host::owner::{self, Owner};
use crate::modern2_audio::{self as av, Req as AvReq};
use crate::modern2_audio_page as ap;
use crate::modern2_help::{self as hp, Req as HpReq};
use crate::modern2_help_page as hpp;
use crate::modern2_optlist::{self as opt, Req};
use crate::modern2_optlist_page as pg;
use crate::modern2_save::{self as sv, Req as SvReq};
use crate::modern2_save_page as svp;
use crate::pause_root;
use rac_engine::ui::font::FontMeasure;
use rac_engine::ui::kit::data::HintKind;
use rac_engine::ui::kit::page::{PageHit, PageLayout, PageScreen};
use rac_engine::ui::kit::{page_draw, Scale};
use rac_engine::viewer::Gpu;
use std::sync::Mutex;
use winit::event::{ElementState, MouseButton, WindowEvent};

/// Which page is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
	Options,
	Audio,
	Help,
	/// [b25 P1b] Save / Load.
	Slots,
}

struct Shown {
	kind: Kind,
	screen: PageScreen,
	layout: PageLayout,
	win: (u32, u32),
	hover: Option<usize>,
	wheel_lines: f64,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Shown>> {
	SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Draws the Options list when the picture `pic` is its (true = the frame is the page's, even with nothing to draw yet).
pub fn page(g: &mut Gpu, pic: u64) -> bool {
	if Owner::Battle.draw(|| crate::battle_menu::page(g, pic))
		|| Owner::Grid.draw(|| crate::host_screens_sub2::page(g, pic))
		|| Owner::Missions.draw(|| crate::host_screens_sub4::page(g, pic))
		|| Owner::Title.draw(|| crate::host_screens_sub5::page(g, pic))
		|| Owner::Special.draw(|| crate::host_screens_sub6::page(g, pic)) {
		*lock() = None;
		return true;
	}
	Owner::List.draw(|| list(g, pic))
}

/// [b73 C] The Challenge Save page when the engine draws no world (host/screens.rs `step`): the screen after the end of the game
/// runs while native refuses the level (the level word already names the next level), so `page` above is never asked. Only this
/// page: every other sub page stays a page over the world. True = the frame is the page's.
pub fn challenge(g: &mut Gpu, pic: u64) -> bool {
	if !sv::picture(pic) || !sv::facts().is_some_and(|f| f.kind == sv::Kind::Challenge) {
		return false;
	}
	Owner::List.draw(|| show(g, pic, Kind::Slots))
}

fn list(g: &mut Gpu, pic: u64) -> bool {
	let kind = if opt::opt_picture(pic) {
		Kind::Options
	} else if hp::picture(pic) {
		Kind::Help
	} else if sv::picture(pic) {
		Kind::Slots
	} else {
		Kind::Audio
	};
	show(g, pic, kind)
}

fn show(g: &mut Gpu, pic: u64, kind: Kind) -> bool {
	if !crate::modern2_style::style().modern() || !(kind != Kind::Audio || av::picture(pic)) {
		*lock() = None;
		return false;
	}
	device_frame();
	let mut s = lock();
	// [b72 X2] The Challenge Save page has no pause root under it: its own header, no root facts needed.
	if kind==Kind::Slots && sv::facts().is_some_and(|f|!f.kind.saves() && f.mode==sv::Mode::Busy) {
        *s=None;
        crate::pc_save::loading(g,pic);
        return true;
    }
    let challenge = (kind == Kind::Slots).then(sv::facts).flatten().filter(|f| f.kind == sv::Kind::Challenge);
	let built = match challenge {
		Some(f) => Some(svp::challenge(&f, sv::bolts(), look())),
		None => pause_root::facts().and_then(|root| match kind {
			Kind::Options => opt::facts().map(|f| pg::page(&root, &f, look())),
			Kind::Audio => av::facts().map(|f| ap::page(&root, &f, look())),
			Kind::Help => hp::facts().map(|f| hpp::page(&root, &f, look())),
			Kind::Slots => sv::facts().map(|f| svp::page(&root, &f, look())),
		}),
	};
	let Some(screen) = built else {
		*s = None; // host/pause_hold.rs keeps the picture only, never stale hits
		return true;
	};
	let (mut layout, mut prims) = page_draw::frame(&screen, &FontMeasure);
	crate::orbit::branch(g,41+kind as u32,&screen,&mut layout,&mut prims);
	let previous = s.as_ref().filter(|k| k.kind == kind);
	let hover = previous.and_then(|k| k.hover);
	let wheel_lines = previous.map_or(0.0, |k| k.wheel_lines);
	crate::host_screens::commit_page(g, prims);
	*s = Some(Shown { kind, screen, layout, win: g.win_size(), hover, wheel_lines });
	drop(s);
	crate::host_screens::ui_feed();
	true
}

fn hit(s: &Shown, x: f32, y: f32) -> PageHit {
	let (dx, dy) = Scale::fit(s.win.0, s.win.1).to_design(x, y);
	s.layout.hit(&s.screen, dx, dy)
}

fn rows_of(s: &Shown) -> usize {
	match s.kind {
		Kind::Options => pg::ROWS.len(),
		Kind::Audio => ap::LABELS.len(),
		Kind::Help => hp::facts().map_or(0, |f| hpp::labels(f.kind).len()),
		Kind::Slots => sv::facts().map_or(0, |f| f.slots.len()),
	}
}

fn back(s: &Shown) {
	match s.kind {
		Kind::Options => opt::request(Req::Back),
		Kind::Audio => av::request(AvReq::Back),
		Kind::Help => hp::request(HpReq::Back),
		Kind::Slots => sv::request(SvReq::Back),
	}
}

/// The box's answer (Yes = true): the Options list's Quit box, or the Save overwrite question.
fn answer(s: &Shown, yes: bool) {
	match s.kind {
		Kind::Slots => sv::request(SvReq::Answer(yes)),
		_ => opt::request(Req::Answer(yes)),
	}
}

/// A hover (`pick` false) or a click (true) on row `i`. Audio sliders: a click on the bar sets that value, a click elsewhere on the
/// row steps it up; the other rows toggle on a click.
fn row_request(s: &Shown, i: usize, pick: bool, x: f32, y: f32) {
	match s.kind {
		Kind::Options => opt::request(Req::Row(i, pick)),
		Kind::Audio if pick && (i == 2 || i == 3) => {
			let (dx, _) = Scale::fit(s.win.0, s.win.1).to_design(x, y);
			let bar = s.layout.panel.as_ref().and_then(|p| p.items.get(i)).and_then(|it| it.bar);
			let target = bar.filter(|b| dx >= b.x && dx <= b.x + b.w && b.w > 0.0).map(|b| ((dx - b.x) / b.w * av::MAX as f32) as u32);
			let cur = av::facts().map_or(0, |f| if i == 2 { f.music } else { f.effects });
			av::request(AvReq::Slide(i, target.unwrap_or((cur + 2 * av::STEP).min(av::MAX))));
		}
		Kind::Audio => av::request(AvReq::Row(i, pick)),
		Kind::Help => hp::request(HpReq::Row(i, pick)),
		Kind::Slots => sv::request(SvReq::Row(i, pick)),
	}
}

/// The retail root row a tab stands for (the page's menu is the root's rows in order).
fn tab_row(s: &Shown, i: usize) -> Option<usize> {
	s.screen.menu.get(i).filter(|m| m.live && !m.selected).map(|_| i)
}

fn move_to(s: &mut Shown, x: f32, y: f32) {
	let asking = s.screen.dialog.is_some();
	match hit(s, x, y) {
		PageHit::Item(i) if !asking && i < rows_of(s) => {
			if s.hover != Some(i) {
				s.hover = Some(i);
				row_request(s, i, false, 0.0, 0.0);
			}
		}
		_ => s.hover = None,
	}
}

fn current_row(s: &Shown) -> usize {
	match s.kind {
		Kind::Options => opt::facts().map_or(0, |f| f.cur),
		Kind::Audio => av::facts().map_or(0, |f| f.cur),
		Kind::Help => hp::facts().map_or(0, |f| f.cur),
		Kind::Slots => sv::facts().map_or(0, |f| f.cur),
	}
}

fn press(s: &Shown, left: bool, right: bool, x: f32, y: f32) {
	let cur = current_row(s);
	match hit(s, x, y) {
		PageHit::Button(i) if left => answer(s, i == 0),
		_ if s.screen.dialog.is_some() => {
			if right {
				answer(s, false);
			}
		}
		PageHit::Item(i) if left && i < rows_of(s) => row_request(s, i, true, x, y),
		PageHit::Menu(i) if left => {
			if let Some(t) = tab_row(s, i) {
				match s.kind {
					Kind::Options => opt::request(Req::Tab(t)),
					Kind::Audio => av::request(AvReq::Tab(t)),
					Kind::Help => hp::request(HpReq::Tab(t)),
					Kind::Slots => sv::request(SvReq::Tab(t)),
				}
			}
		}
		PageHit::Hint(HintKind::Reset) if left => crate::modern_open::request_open(),
		PageHit::Hint(HintKind::Change) if left => row_request(s, cur, true, 0.0, 0.0),
		PageHit::Hint(HintKind::Back) if left => back(s),
		_ if right => back(s),
		_ => {}
	}
}

/// The window's events while the page is up (the PC page is down). True = the page's (a click never reaches the game: the left button is
/// the game's Circle).
pub fn event(ui_pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	match owner::current() {
		Owner::Battle => return crate::battle_menu::event(ui_pos, event),
		Owner::Grid => return crate::host_screens_sub2::event(ui_pos, event),
		Owner::Vendor => return crate::host_screens_sub3::event(ui_pos, event),
		Owner::Missions => return crate::host_screens_sub4::event(ui_pos, event),
		Owner::Title => return crate::host_screens_sub5::event(ui_pos, event),
		Owner::Special => return crate::host_screens_sub6::event(ui_pos, event),
		Owner::List => {}
		_ => return false,
	}
	let mut g = lock();
	let Some(s) = g.as_mut() else { return false };
	match event {
		WindowEvent::CursorMoved { position, .. } => {
			move_to(s, position.x as f32, position.y as f32);
			false
		}
		WindowEvent::MouseWheel { delta, .. } => {
			if s.screen.dialog.is_none() {
				let (cur, n) = (current_row(s), rows_of(s));
				if let Some(i) = crate::host_screens_sub4::scroll_row(&mut s.wheel_lines, delta, cur, n) {
					s.hover = None;
					row_request(s, i, false, 0.0, 0.0);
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

/// `RAC3_UI_FEED` steps ("F:move:X,Y", "F:click:X,Y", "F:right") from game field F while this page is up; true = the step was taken.
pub fn feed_step(step: &str) -> bool {
	match owner::current() {
		Owner::Grid => return crate::host_screens_sub2::feed_step(step),
		Owner::Vendor => return crate::host_screens_sub3::feed_step(step),
		Owner::Missions => return crate::host_screens_sub4::feed_step(step),
		Owner::Title => return crate::host_screens_sub5::feed_step(step),
		Owner::Special => return crate::host_screens_sub6::feed_step(step),
		Owner::List => {}
		_ => return false,
	}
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

/// A page of this module is shown (the feed steps go to it).
pub fn shown() -> bool {
	match owner::current() {
		Owner::Battle => crate::battle_menu::shown(),
		Owner::Grid => crate::host_screens_sub2::shown(),
		Owner::Vendor => crate::host_screens_sub3::shown(),
		Owner::Missions => crate::host_screens_sub4::shown(),
		Owner::Title => crate::host_screens_sub5::shown(),
		Owner::Special => crate::host_screens_sub6::shown(),
		Owner::List => lock().is_some(),
		_ => false,
	}
}
