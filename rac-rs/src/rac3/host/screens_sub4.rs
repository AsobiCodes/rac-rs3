//! [PC] [b26 P2f] Window side of the Modern 2.0 Missions and Controls / Camera pages (twin of host/screens_sub.rs; game sides
//! modern2_ms.rs / modern2_ctl.rs, builders modern2_ms_page.rs / modern2_ctl_page.rs). Draws over a picture it owns (the retail pause
//! drawing is left out); the mouse: Controls rows hover = move the retail cursor, click = toggle (the speed bar: a click sets that
//! value), a tab goes back to the root and picks it, right click / the Back hint backs out. `RAC3_UI_FEED` steps work here too.
use crate::host_screens::{device_frame, look};
use crate::modern2_ctl::{self as ct, Req as CtReq};
use crate::modern2_ctl_page as ctp;
use crate::modern2_ms::{self as ms, Req as MsReq};
use crate::modern2_ms_page as msp;
use crate::pause_root;
use rac_engine::ui::font::FontMeasure;
use rac_engine::ui::kit::data::HintKind;
use rac_engine::ui::kit::page::{PageHit, PageLayout, PageScreen};
use rac_engine::ui::kit::{page_draw, Scale};
use rac_engine::viewer::Gpu;
use std::sync::Mutex;
use winit::event::{ElementState, MouseButton, WindowEvent};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
	Missions,
	Controls,
}

struct Shown {
	kind: Kind,
	screen: PageScreen,
	layout: PageLayout,
	win: (u32, u32),
	hover: Option<usize>,
	missions: Option<std::sync::Arc<ms::Facts>>,
	wheel_lines: f64,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Shown>> {
	SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Draws the page when picture `pic` is Missions' or Controls' (true = the frame is the page's, even with nothing to draw yet).
pub fn page(g: &mut Gpu, pic: u64) -> bool {
	let exact = crate::battle_menu::snapshot::missions(pic);
    let kind = if exact.is_some() || (!crate::retail_ui::locked(pic) && ms::picture(pic)) {
		Kind::Missions
	} else if ct::picture(pic) {
		Kind::Controls
	} else {
		*lock() = None;
		return false;
	};
	if !crate::modern2_style::style().modern() {
		*lock() = None;
		return false;
	}
	device_frame();
	let mut s = lock();
	let missions = if kind == Kind::Missions { exact.or_else(ms::facts) } else { None };
	let ship = kind == Kind::Missions && crate::retail_ui::locked(pic)
        && (crate::battle_menu::snapshot::from_chart(pic)
            || (crate::retail_ui::pages::root(pic).is_none() && pause_root::facts().is_none()));
    let root = if ship {
        Some(pause_root::Facts {
            rows: vec![pause_root::Row { text: msp::TAB_ID, live: true }],
            site: missions.as_ref().map(|f| f.place.clone()),
            ..Default::default()
        })
    } else {
        crate::retail_ui::pages::root(pic).map(|(f, _, _)| f).or_else(pause_root::facts)
    };
    let built = root.and_then(|root| match kind {
		Kind::Missions => missions.as_ref().map(|f| {
			let changed = s.as_ref().and_then(|v|v.missions.as_ref()).is_none_or(|old| !std::sync::Arc::ptr_eq(old,f));
			let trace = (changed && std::env::var_os("RAC3_MISSION_TRACE").is_some()).then(std::time::Instant::now);
			let pic = crate::modern2_ms_pic::show(f);
			if let Some(start) = trace {
				eprintln!("rac3: missions field={} row={}/{} photo={} banner={} atlas_us={}",
					pause_root::field_now(),f.selected+1,f.missions.len(),pic[0].is_some(),pic[1].is_some(),start.elapsed().as_micros());
			}
			msp::page(&root, f, look(), pic)
		}),
		Kind::Controls => ct::facts().map(|f| crate::modern2_grid_page::Built { screen: ctp::page(&root, &f, look()), prims: Vec::new(), owned: Vec::new(), cells: Vec::new() }),
	});
	let Some(mut b) = built else {
		*s = None; // host/pause_hold.rs keeps the picture only, never stale hits
		return true;
	};
	if ship {
        b.screen.menu.truncate(1);
        b.screen.hints.retain(|hint| hint.kind == HintKind::Back);
        if let Some(shell) = b.screen.shell.as_mut() {
            shell.bolts.clear();
            shell.label.clear();
        }
    }
	let (mut layout, mut prims) = page_draw::frame(&b.screen, &FontMeasure);
    if crate::orbit::enabled() && let Some(f)=missions.as_ref(){
        let mut page=rac_engine::ui::orbit::Page::new(50);
        let mut more=b.prims;
        crate::orbit::branches::mission(&mut page,&mut more,f,crate::modern2_ms_pic::show(f)[0]);
        prims.extend(more);
        rac_engine::ui::orbit::paint::branch(&b.screen,&mut layout,&mut prims);
        g.ui_gpu.orbit.show(page);
    }else{
        prims.extend(b.prims);
        crate::orbit::branch(g,50+kind as u32,&b.screen,&mut layout,&mut prims);
    }
	let hover = s.as_ref().and_then(|k| k.hover);
	crate::host_screens::commit_page(g, prims);
	let wheel_lines = s.as_ref().filter(|s|s.kind == kind).map_or(0.0,|s|s.wheel_lines);
	*s = Some(Shown { kind, screen: b.screen, layout, win: g.win_size(), hover, missions, wheel_lines });
	drop(s);
	crate::host_screens::ui_feed();
	true
}

fn design(s: &Shown, x: f32, y: f32) -> (f32, f32) {
	Scale::fit(s.win.0, s.win.1).to_design(x, y)
}

fn back(s: &Shown) {
	match s.kind {
		Kind::Missions => ms::request(MsReq::Back),
		Kind::Controls => ct::request(CtReq::Back),
	}
}

fn tab(s: &Shown, t: usize) {
	match s.kind {
		Kind::Missions => ms::request(MsReq::Tab(t)),
		Kind::Controls => ct::request(CtReq::Tab(t)),
	}
}

fn rows_of(s: &Shown) -> usize {
	if s.kind == Kind::Controls {
		ct::facts().map_or(0, |f| f.labels.len())
	} else {
		0
	}
}

fn move_to(s: &mut Shown, x: f32, y: f32) {
	let (dx, dy) = design(s, x, y);
	match s.layout.hit(&s.screen, dx, dy) {
		PageHit::Item(i) if i < rows_of(s) => {
			if s.hover != Some(i) {
				s.hover = Some(i);
				ct::request(CtReq::Row(i, false));
			}
		}
		_ => s.hover = None,
	}
}

/// A click on Controls row `i`: the speed bar sets that value (a click elsewhere on the row steps it up), the other rows toggle.
fn click_row(s: &Shown, i: usize, dx: f32) {
	if i != ct::SLIDER_ROW {
		return ct::request(CtReq::Row(i, true));
	}
	let bar = s.layout.panel.as_ref().and_then(|p| p.items.get(i)).and_then(|it| it.bar);
	let cur = ct::facts().map_or(0, |f| f.speed);
	let target = bar.filter(|b| dx >= b.x && dx <= b.x + b.w && b.w > 0.0).map(|b| ((dx - b.x) / b.w * ct::MAX as f32).round() as u32);
	ct::request(CtReq::Slide(target.unwrap_or((cur + 10).min(ct::MAX))));
}

fn press(s: &Shown, left: bool, right: bool, x: f32, y: f32) {
	let (dx, dy) = design(s, x, y);
	if left && s.kind == Kind::Missions {
		if let Some(i) = s.missions.as_ref().and_then(|f|msp::hit(f,dx,dy)) {
			ms::request(MsReq::Row(i));
			return;
		}
	}
	match s.layout.hit(&s.screen, dx, dy) {
		PageHit::Item(i) if left && i < rows_of(s) => click_row(s, i, dx),
		PageHit::Menu(i) if left => {
			if s.screen.menu.get(i).is_some_and(|m| m.live && !m.selected) {
				tab(s, i);
			}
		}
		PageHit::Hint(HintKind::Reset) if left => crate::modern_open::request_open(),
		PageHit::Hint(HintKind::Change) if left => ct::request(CtReq::Row(ct::facts().map_or(0, |f| f.cur), true)),
		PageHit::Hint(HintKind::Back) if left => back(s),
		_ if right => back(s),
		_ => {}
	}
}

pub(crate) fn scroll_lines(remainder: &mut f64, delta: &winit::event::MouseScrollDelta) -> Option<isize> {
	use winit::event::MouseScrollDelta;
	let step = match delta {
		MouseScrollDelta::LineDelta(_,lines) => -*lines as f64,
		MouseScrollDelta::PixelDelta(p) => -p.y / crate::pc_controls::WHEEL_PX as f64,
	};
	if !step.is_finite() { return None; }
	*remainder += step;
	let lines = remainder.trunc();
	*remainder -= lines;
	(lines != 0.0).then_some(lines as isize)
}

pub(crate) fn scroll_row(remainder: &mut f64, delta: &winit::event::MouseScrollDelta, cur: usize, n: usize) -> Option<usize> {
	let next = cur.saturating_add_signed(scroll_lines(remainder, delta)?).min(n.checked_sub(1)?);
	(next != cur).then_some(next)
}

/// The window's events while the page is up. True = the page's (a click never reaches the game).
pub fn event(ui_pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	let mut g = lock();
	let Some(s) = g.as_mut() else { return false };
	match event {
		WindowEvent::CursorMoved { position, .. } => {
			move_to(s, position.x as f32, position.y as f32);
			false
		}
		WindowEvent::MouseWheel { delta, .. } if s.kind == Kind::Missions => {
			if let Some(lines) = scroll_lines(&mut s.wheel_lines,delta) {
				ms::request(MsReq::Scroll(lines));
			}
			true
		}
		WindowEvent::MouseWheel { delta, .. } => {
			if let Some(f) = ct::facts() {
				if let Some(i) = crate::host_screens_sub4::scroll_row(&mut s.wheel_lines, delta, f.cur, f.labels.len()) {
					s.hover = None;
					ct::request(CtReq::Row(i, false));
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
		Some(("wheel", t)) if s.kind == Kind::Missions => {
			let Ok(y) = t.trim().parse::<f32>() else { return false };
			let delta = winit::event::MouseScrollDelta::LineDelta(0.0,y);
			if let Some(lines) = scroll_lines(&mut s.wheel_lines,&delta) { ms::request(MsReq::Scroll(lines)); }
		}
		_ if step == "right" => press(s, false, true, 0.0, 0.0),
		_ => return false,
	}
	true
}

pub fn shown() -> bool {
	lock().is_some()
}

#[cfg(test)]
mod tests {
	use super::scroll_lines;
	use winit::{dpi::PhysicalPosition,event::MouseScrollDelta::{LineDelta, PixelDelta}};

	#[test]
	fn mission_wheel_keeps_fractional_trackpad_motion_and_direction() {
		let mut d = 0.0;
		let mut feed = |delta| scroll_lines(&mut d,&delta);
		let half = crate::pc_controls::WHEEL_PX as f64 / 2.0;
		assert_eq!(feed(LineDelta(0.0,-1.0)),Some(1));
		assert_eq!(feed(LineDelta(0.0,3.0)),Some(-3));
		assert_eq!(feed(PixelDelta(PhysicalPosition::new(0.0,-half))),None);
		assert_eq!(feed(PixelDelta(PhysicalPosition::new(90.0,0.0))),None);
		assert_eq!(feed(PixelDelta(PhysicalPosition::new(0.0,-half))),Some(1));
		assert_eq!(feed(LineDelta(0.0,f32::NAN)),None);
		assert_eq!(feed(LineDelta(0.0,1.0)),Some(-1));
	}
}
