//! [PC] [b23 P2c] Window side of the Modern 2.0 Weapons grid (twin of host/screens_sub.rs; game side modern2_grid.rs, builder
//! modern2_grid_page.rs): the page's shell and tabs come from `page_draw::frame`, the hex cells and side panel are appended as prims,
//! mouse hover moves the retail cursor (once per cell), a left click on a cell selects it (Cross), a tab goes back to the root, right
//! click / Back hint backs out. `RAC3_UI_FEED` steps ("F:move:X,Y", "F:click:X,Y", "F:right") work here too.
use crate::host_screens::{device_frame, look};
use crate::modern2_grid::{self as mg, Req};
use crate::modern2_grid_page as gp;
use crate::modern2_vendor_page as vp;
use crate::pause_root;
use rac_engine::ui::font::FontMeasure;
use rac_engine::ui::kit::data::HintKind;
use rac_engine::ui::kit::page::{PageHit, PageLayout, PageScreen};
use rac_engine::ui::kit::skin2::grid;
use rac_engine::ui::kit::{page_draw, Scale};
use rac_engine::viewer::Gpu;
use rac_engine::ui::prim::Rect;
use std::sync::Mutex;
use winit::event::{ElementState, MouseButton, WindowEvent};

struct Shown {
	kind: mg::Kind,
	selected: usize,
	upgrade: Option<u8>,
	slot: usize,
	wheel_lines: f64,
	screen: PageScreen,
	layout: PageLayout,
	cells: Vec<Rect>,
	owned: Vec<bool>,
	win: (u32, u32),
	hover: Option<usize>,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Shown>> {
	SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Draws the Weapons grid when picture `pic` is its (true = the frame is the page's).
pub fn page(g: &mut Gpu, pic: u64) -> bool {
	if !crate::modern2_style::style().modern() || !mg::picture(pic) {
		*lock() = None;
		return false;
	}
	rac_engine::viewer::gpu::menu_model::set_item_preview_ambient(0.9); // [b70 M2] R&C3 only: previews as bright as the game's own
	device_frame();
	let built = pause_root::facts().zip(mg::facts()).map(|(root, f)| {
		let selected = f.cur.1 * f.kind.cols() + f.cur.0;
		let ready = !crate::orbit::enabled() && matches!(f.kind, mg::Kind::Weapons | mg::Kind::Gadgets)
			&& f.cells.get(selected).and_then(|c| c.model).is_some_and(|class| vp::turntable(g,class,gp::art()));
		vp::prepare(f.cells.iter().filter_map(|c| c.model));
		(gp::page_with_model(&root, &f, look(), ready), ready, f.kind, selected, f.slot, gp::upgrade_slot(&f), f)
	});
	let mut s = lock();
	let Some((b, ready, kind, selected, slot, upgrade, facts)) = built else {
		*s = None; // host/pause_hold.rs keeps the picture only, never stale hits
		return true;
	};
	let (mut layout, mut prims) = page_draw::frame(&b.screen, &FontMeasure);
	if ready {
		rac_engine::vendor_page::cut_scrim(&mut prims, layout.scrim(), gp::art());
	}
	if crate::orbit::enabled() {
		let (page,draw)=crate::orbit::inventory::page(&facts,&b,&mut layout,selected);
		g.ui_gpu.orbit.show(page);
		prims=draw;
	} else {prims.extend(b.prims);}
	let previous = s.as_ref().filter(|v| v.kind == kind);
	let hover = previous.and_then(|k| k.hover);
	let wheel_lines = previous.map_or(0.0, |v| v.wheel_lines);
	crate::host_screens::commit_page(g, prims);
	*s = Some(Shown { kind, selected, slot, upgrade, wheel_lines, screen: b.screen, layout, cells: b.cells.into_iter().map(|(_, r)| r).collect(), owned: b.owned, win: g.win_size(), hover });
	drop(s);
	crate::host_screens::ui_feed();
	true
}

fn design(s: &Shown, x: f32, y: f32) -> (f32, f32) {
	Scale::fit(s.win.0, s.win.1).to_design(x, y)
}

fn cell_at(s: &Shown, x: f32, y: f32) -> Option<usize> {
	let (dx, dy) = design(s, x, y);
	grid::hit(&s.cells, false, dx, dy).filter(|&i| s.owned.get(i).copied().unwrap_or(false))
}

fn move_to(s: &mut Shown, x: f32, y: f32) {
	match cell_at(s, x, y) {
		Some(i) if s.hover != Some(i) => {
			s.hover = Some(i);
			mg::request(Req::Cell(i, false));
		}
		Some(_) => {}
		None => s.hover = None,
	}
}

fn wheel_slot(slot: usize, lines: isize) -> usize {
	(slot + lines.rem_euclid(8) as usize) % 8
}

#[test]
fn quick_pointer_uses_the_rendered_layout_and_wraps() {
	for (width,height) in [(1280,720),(2560,1440),(3840,2160)] {
		let scale = Scale::fit(width,height);
		let at = |x: f32, y: f32| scale.to_design(x * width as f32 / 2560., y * height as f32 / 1440.);
		let (x,y) = at(2136.,660.);
		assert_eq!(quick_hit(x,y),Some(Req::Slot(2)));
		let (x,y) = at(1952.,660.);
		assert_eq!(quick_hit(x,y),Some(Req::Ring));
		let (x,y) = at(797.,622.);
		assert_eq!(grid::hit(&gp::layout_of(mg::Kind::Quick),false,x,y),Some(2));
	}
	assert_eq!(wheel_slot(0,-1),7);
	assert_eq!(wheel_slot(7,1),0);
	assert_eq!(wheel_slot(2,-10),0);
}

fn quick_hit(x: f32, y: f32) -> Option<Req> {
	let panel = grid::SIDE_PANEL;
	let centre = (panel.cx(), panel.y + 150.0);
	let near = |(a,b): (f32,f32)| (x-a).hypot(y-b) <= 35.0;
	if near(centre) { return Some(Req::Ring); }
	(0..8).find(|&i| near(gp::ring_slot(centre,92.0,i))).map(Req::Slot)
}

#[test]
fn quick_ring_targets_match_the_drawn_plates() {
	let p = grid::SIDE_PANEL;
	let c = (p.cx(), p.y + 150.0);
	assert_eq!(quick_hit(c.0,c.1),Some(Req::Ring));
	for i in 0..8 {
		let (x,y) = gp::ring_slot(c,92.0,i);
		assert_eq!(quick_hit(x,y),Some(Req::Slot(i)));
	}
	assert_eq!(quick_hit(p.x,p.y),None);
}

fn press(s: &Shown, left: bool, right: bool, x: f32, y: f32) {
	let (dx, dy) = design(s, x, y);
	if left && s.kind == mg::Kind::Weapons && crate::hero_tree::press_weapons(dx, dy) {
		return;
	}
	if let (true, Some(i)) = (left, cell_at(s, x, y)) {
		return mg::request(Req::Cell(i, true));
	}
	if left && gp::UPGRADE.contains(dx,dy) {
		if let Some(item) = s.upgrade { return crate::omni_pc::request(item); }
	}
	if left && s.kind == mg::Kind::Quick {
		if let Some(req) = quick_hit(dx,dy) { return mg::request(req); }
	}
	match s.layout.hit(&s.screen, dx, dy) {
		PageHit::Menu(i) if left => {
			if s.screen.menu.get(i).is_some_and(|m| m.live && !m.selected) {
				mg::request(Req::Tab(i));
			}
		}
		PageHit::Hint(HintKind::Change) if left && s.owned.get(s.selected) == Some(&true) => mg::request(Req::Cell(s.selected, true)),
		PageHit::Hint(HintKind::Reset) if left => crate::modern_open::request_open(),
		PageHit::Hint(HintKind::Back) if left => mg::request(Req::Back),
		_ if right => mg::request(Req::Back),
		_ => {}
	}
}

fn wheel(s: &mut Shown, delta: &winit::event::MouseScrollDelta) {
	if let Some(lines) = crate::host_screens_sub4::scroll_lines(&mut s.wheel_lines,delta) {
		s.slot = wheel_slot(s.slot, lines);
		mg::request(Req::Slot(s.slot));
	}
}

/// The window's events while the grid is up. True = the page's.
pub fn event(ui_pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	let mut g = lock();
	let Some(s) = g.as_mut() else { return false };
	match event {
		WindowEvent::CursorMoved { position, .. } => {
			move_to(s, position.x as f32, position.y as f32);
			false
		}
		WindowEvent::MouseWheel { delta, .. } if s.kind == mg::Kind::Quick => {
			wheel(s,delta);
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
		Some(("wheel", ticks)) if s.kind == mg::Kind::Quick => {
			let Ok(y) = ticks.parse::<f32>() else { return false };
			wheel(s,&winit::event::MouseScrollDelta::LineDelta(0.0,y));
		}
		_ if step == "right" => press(s, false, true, 0.0, 0.0),
		_ => return false,
	}
	true
}

pub fn shown() -> bool {
	lock().is_some()
}
