//! Native vendor. A hit is tied to the exact offer that was drawn.
use crate::host_screens::{device_frame, look};
use crate::modern2_vendor::{self as mv, Req};
use crate::modern2_vendor_page as vp;
use rac_engine::ui::kit::data::HintKind;
use rac_engine::ui::kit::Scale;
use rac_engine::ui::prim::Rect;
use rac_engine::viewer::Gpu;
use std::sync::Mutex;
use winit::event::{ElementState, MouseButton, WindowEvent};

struct Shown {
	offer: std::sync::Arc<rac_engine::vendor_page::Facts>,
	rows: Vec<(usize, Rect)>,
	buy: Option<Rect>,
	yes: Option<Rect>,
	no: Option<Rect>,
	hints: Vec<(HintKind, Rect)>,
	win: (u32, u32),
	hover: Option<usize>,
	wheel_lines: f64,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Shown>> {
	SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Draws the vendor page when picture `pic` is its (true = the frame is the page's).
pub fn page(g: &mut Gpu, offer: Option<std::sync::Arc<rac_engine::vendor_page::Facts>>, iso: &str) -> bool {
	g.preview = None;
	vp::disc(iso);
	let Some(f) = offer else { *lock() = None; return false };
	device_frame();
	if let Some(class) = f.model.filter(|_| !crate::orbit::enabled() && (!f.confirm || f.armor)) { vp::turntable(g,class,rac_engine::vendor_page::MODEL); }
	vp::prepare(f.models.iter().copied().flatten());
	let b = if crate::orbit::enabled(){
		let l=look();
		let (mut p,mut b)=rac_engine::vendor_page::orbit::build(&f,rac_engine::vendor_page::Look{lang:l.lang,device:l.device,glyphs:l.glyphs});
		if crate::pause_root::draw::enabled() {
			crate::orbit_passage::signal::supplement(&f,&mut b.prims);
		}
		if !f.armor {
			p.heading = crate::orbit::gear::angle(f.model);
			if rac_engine::devtune::f32("weapon_upright", 0.) > 0.5 {
				// The bulk refill has its own exhibit, confirmation has no model.
				p.model_basis = f.model.filter(|id| p.model == Some(*id)).and_then(crate::orbit::show::weapon_basis);
			}
		}
        g.ui_gpu.orbit.show(p);
		b
	} else {vp::page(&f, look(), g.preview.is_some())};
	let mut s = lock();
	let previous = s.as_ref().filter(|k| k.offer.confirm == f.confirm);
	let hover = previous.and_then(|k| k.hover);
	let wheel_lines = previous.map_or(0.0, |k| k.wheel_lines);
	g.ui_gpu.set_scene(b.prims);
	*s = Some(Shown { offer: f, rows: b.rows, buy: b.buy, yes: b.yes, no: b.no, hints: b.hints, win: g.win_size(), hover, wheel_lines });
	drop(s);
	crate::host_screens::ui_feed();
	true
}

fn design(s: &Shown, x: f32, y: f32) -> (f32, f32) {
	Scale::fit(s.win.0, s.win.1).to_design(x, y)
}

fn row_at(s: &Shown, x: f32, y: f32) -> Option<usize> {
	let (dx, dy) = design(s, x, y);
	s.rows.iter().find(|(_, r)| r.contains(dx, dy)).map(|(i, _)| *i)
}

fn move_to(s: &mut Shown, x: f32, y: f32) {
	if s.offer.confirm { return; }
	match row_at(s, x, y) {
		Some(i) if s.hover != Some(i) => {
			s.hover = Some(i);
			mv::request(Req::Tile(i), &s.offer);
		}
		Some(_) => {}
		None => s.hover = None,
	}
}

fn press(s: &Shown, left: bool, right: bool, x: f32, y: f32) {
	let (dx, dy) = design(s, x, y);
	if left {
		if s.yes.is_some_and(|r| r.contains(dx, dy)) {
			return mv::request(Req::Buy, &s.offer);
		}
		if s.no.is_some_and(|r| r.contains(dx, dy)) {
			return mv::request(Req::Leave, &s.offer);
		}
		if s.yes.is_some() {
			return;
		}
		if s.buy.is_some_and(|r| r.contains(dx, dy)) {
			return mv::request(Req::Buy, &s.offer);
		}
		if let Some(i) = row_at(s, x, y) {
			return mv::request(Req::Tile(i), &s.offer);
		}
		if s.hints.iter().any(|(k, r)| *k == HintKind::Back && r.contains(dx, dy)) {
			return mv::request(Req::Leave, &s.offer);
		}
		if s.hints.iter().any(|(k, r)| *k == HintKind::Change && r.contains(dx, dy)) && s.buy.is_some() {
			return mv::request(Req::Buy, &s.offer);
		}
	} else if right {
		mv::request(Req::Leave, &s.offer);
	}
}

/// The window's events while the vendor page is up. True = the page's.
pub fn event(ui_pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	let mut g = lock();
	let Some(s) = g.as_mut() else { return false };
	match event {
		WindowEvent::CursorMoved { position, .. } => {
			move_to(s, position.x as f32, position.y as f32);
			false
		}
		WindowEvent::MouseWheel { delta, .. } => {
			if !s.offer.confirm {
				if let Some(i) = crate::host_screens_sub4::scroll_row(&mut s.wheel_lines, delta, s.offer.sel, s.offer.count) {
					s.hover = None;
					mv::request(Req::Tile(i), &s.offer);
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

#[test]
fn modal_ignores_hover_over_underlying_rows() {
	let mut s = Shown {
		offer: std::sync::Arc::new(rac_engine::vendor_page::Facts { confirm:true, ..Default::default() }),
		rows: vec![(3,Rect::new(0.,0.,100.,100.))], buy: None, yes: None, no: None,
		hints: Vec::new(), win: (1280,720), hover: Some(2),
	};
	assert_eq!(row_at(&s,25.,25.), Some(3));
	move_to(&mut s,25.,25.);
	assert_eq!(s.hover,Some(2));
}
