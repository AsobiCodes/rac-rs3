use super::space::{Flight,Hit};
use std::time::Instant;
use super::{Action, Facts, active, picture, request};
use crate::host_screens::{device_frame, look};
use crate::modern2_pause::Look;
use rac_engine::ui::kit::Scale;
use rac_engine::ui::kit::skin2::{self as k, col};
use rac_engine::ui::prim::{Align, FontRole, Prim, Rect, Symbol};
use crate::kbm_prompts::lead;
use rac_engine::viewer::Gpu;
use rac_engine::viewer::targets::{RETAIL_HD_TEX, RETAIL_OV_TEX};
use std::sync::{Arc, Mutex};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

const VENDOR: Rect = Rect::new(623.0, 569.0, 266.0, 49.0);
const SELECT: Rect = Rect::new(904.0, 569.0, 278.0, 49.0);

fn row(f: &Facts, i: usize) -> Option<Rect> {
	let top = crate::modern2_sp_page::top_of(f.selected, f.rows.len());
	let slot = i.checked_sub(top)?;
	(slot < crate::modern2_sp_page::SHOWN).then(|| Rect::new(79.0, 142.0 + 80.0 * slot as f32, 453.0, 69.0))
}

fn list(out: &mut Vec<Prim>, f: &Facts) {
	k::side_panel(out, Rect::new(48.0, 106.0, 516.0, 550.0));
	for (i, item) in f.rows.iter().enumerate() {
		let Some(rect) = row(f, i) else { continue };
		let sel = i == f.selected;
		k::row_box(out, rect, k::CUT_ROW, sel, item.done && !sel);
		if sel { k::marker(out, rect.x + 15.0, rect.cy()); }
		let (colour, _) = k::row_colours(sel, item.done && !sel);
		k::text(out, rect.x + 38.0, rect.cy(), FontRole::Condensed, 21.0, col::CYAN, Align::Left, 34.0, 0.0, &format!("{:02}", i + 1));
		k::text(out, rect.x + 82.0, rect.cy(), FontRole::SemiBold, 19.0, colour, Align::Left, rect.w - 105.0, 0.0, &item.name);
	}
}

fn details(out: &mut Vec<Prim>, f: &Facts, look: Look, image: Option<u32>) {
	k::side_panel(out, Rect::new(578.0, 106.0, 654.0, 550.0));
	if let Some(chart) = &f.galaxy {
		super::galaxy::details(out,f,chart,look,image);
		return;
	}
	let x = 623.0;
	let w = 559.0;
	let heading = if f.part.is_empty() { &f.rows[f.selected].name } else { &f.part };
	k::text(out, x, 159.0, FontRole::Condensed, 17.0, col::CYAN, Align::Left, w, 0.07, &f.operation.trim_end_matches(':').to_uppercase());
	k::text(out, x, 192.0, FontRole::Condensed, 31.0, col::GOLD_LIGHT, Align::Left, w, 0.02, heading);
	k::fade_line(out, x, x + w, 221.0);
	if let Some(id) = image {
		k::art_box(out, Rect::new(945.0, 241.0, 237.0, 220.0));
		out.push(Prim::Image { rect: Rect::new(951.0, 247.0, 225.0, 208.0), id, radius: 0.0, tint: col::WHITE });
	}
	let (cols, width) = if image.is_some() { (32, 300.0) } else { (60, w) };
	for (i, line) in crate::modern2_grid_page::wrap(&f.brief, cols).iter().take(10).enumerate() {
		k::text(out, x, 254.0 + 23.0 * i as f32, FontRole::Regular, 17.0, col::BODY, Align::Left, width, 0.0, line);
	}
	if !f.amount.is_empty() {
		k::fade_line(out, x, x + w, 490.0);
		k::text(out, x, 524.0, FontRole::SemiBold, 18.0, col::LABEL, Align::Left, 310.0, 0.0, &f.prize);
		k::text(out, x + w - 46.0, 524.0, FontRole::Condensed, 29.0, col::GOLD, Align::Right, 200.0, 0.0, &f.amount);
		k::bolt_icon(out, x + w - 18.0, 524.0, 25.0);
	}
	if !f.vendor.is_empty() { k::button(out, VENDOR, false, &lead(look, Symbol::Square, "F"), &f.vendor); }
	k::button(out, SELECT, true, &lead(look, Symbol::Cross, "Enter"), &f.select);
}

pub(crate) fn build(f: &Facts, look: Look, photo: Option<u32>) -> Vec<Prim> {
	let mut out = vec![Prim::Backdrop { blur_px: 6.0, scrim: col::NAVY_SCRIM }];
	k::frame_window(&mut out);
	let bar = Rect::new(48.0, 24.0, 1184.0, 68.0);
	k::header(&mut out, bar);
	k::text(&mut out, 89.0, bar.cy(), FontRole::Condensed, 30.0, col::GOLD, Align::Left, 970.0, 0.04, &f.title);
	k::text(&mut out, 1181.0, bar.cy(), FontRole::Condensed, 24.0, col::TEXT, Align::Right, 114.0, 0.0, &format!("{} / {}", f.selected + 1, f.rows.len()));
	list(&mut out, f);
	details(&mut out, f, look, photo);
	out
}

struct Shown {
	f: Arc<Facts>,
	win: (u32, u32),
	hover: Option<usize>,
	flight: Option<(Flight,Instant)>,
}
static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

pub fn shown() -> bool {
	active() && SHOWN.lock().unwrap().is_some()
}

pub fn page(g: &mut Gpu, pic: u64) -> bool {
	let mut guard = SHOWN.lock().unwrap();
	let Some(f) = picture(pic).filter(|_| crate::modern2_style::style().modern()) else {
		*guard = None;
		return false;
	};
	g.hud.retain(|q| q.tex != RETAIL_OV_TEX && q.tex != RETAIL_HD_TEX);
	device_frame();
	let photo = f.picture.as_ref().map(|img| {
		// Slots are bounded by the list length, never by idle or animation frames.
		let id = (if f.galaxy.is_some() {0xb740} else {0xb700}) + f.selected as u32;
		if !rac_engine::ui::images::has(id) || !guard.as_ref().is_some_and(|s| s.f.selected == f.selected && s.f.picture.as_ref().is_some_and(|i| Arc::ptr_eq(i, img))) {
			crate::icons::put(id, (**img).clone());
		}
		id
	});
	let hover = guard.as_ref().and_then(|s| s.hover);
	let flight = if let Some(chart) = f.galaxy.as_ref().filter(|_|crate::modern2_style::orbit()){
		let now=Instant::now();
		let (mut flight,last)=guard.as_mut().and_then(|s|s.flight.take()).filter(|_|g.ui_gpu.orbit.chart_open()).unwrap_or_else(||(Flight::default(),now));
		let data=super::galaxy::orbit(&f,chart,look(),photo);
		let push=super::STATE.lock().unwrap().as_mut().and_then(|s|s.travel.take());
		if data.here!=Some(data.selected) && push.is_some_and(|k|k.abs_diff(pic)<=3){flight.travel();}
		let look = look();
        let controls = crate::retail_ui::locked(pic).then(|| {
            use rac_engine::ui::prim::Symbol::{Square, Cross, Triangle};
            let lang = look.lang.min(4);
            super::space::Controls {
                available: &chart.available,
                collectible: &chart.collectible,
                icon: crate::icons::counter(0),
                glyphs: [Square, Cross, Triangle].map(|s| look.glyphs.glyph(crate::kbm_prompts::physical_symbol(s))),
                back: if chart.cancel.is_empty() { ["Back","Retour","Zurück","Atrás","Indietro"][lang] } else { &chart.cancel },
                locked: ["Locked","Verrouillé","Gesperrt","Bloqueado","Bloccato"][lang],
            }
        });
        let dt = now.saturating_duration_since(last).as_secs_f32().max(0.001);
        let (p,prims)=flight.page_with_controls(&data, dt, controls.as_ref());
		g.ui_gpu.orbit.show(p);
		g.ui_gpu.set_scene(prims);
		Some((flight,now))
	}else{
		g.ui_gpu.set_scene(build(&f, look(), photo));
		None
	};
	*guard = Some(Shown { f, win: g.win_size(), hover, flight });
	true
}

fn hit(s: &Shown, x: f32, y: f32) -> Option<usize> {
	if let Some((flight,_))=&s.flight {
		return match flight.hit(x,y){Some(Hit::Destination(i))=>Some(i),_=>None};
	}
	(0..s.f.rows.len()).find(|&i| row(&s.f, i).is_some_and(|r| r.contains(x, y)))
		.or_else(|| s.f.galaxy.as_ref()?.hit(x,y,s.f.selected))
}

pub fn event(ui_pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	if !active() { return false; }
	let mut guard = SHOWN.lock().unwrap();
	let Some(s) = guard.as_mut() else { return false };
	let scale = Scale::fit(s.win.0, s.win.1);
	match event {
		WindowEvent::CursorMoved { position, .. } => {
			let (x, y) = scale.to_design(position.x as f32, position.y as f32);
			let next = hit(s, x, y);
			if let Some(i) = next.filter(|&i| Some(i) != s.hover && i != s.f.selected) {
				request(Action::Move(i), &s.f);
			}
			s.hover = next;
			false
		}
		WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
			let Some((x, y)) = ui_pos else { return true };
			let (x, y) = scale.to_design(x, y);
			if let Some((flight,_))=&s.flight {
				match flight.hit(x,y) {
					Some(Hit::Destination(i)) if i!=s.f.selected=>request(Action::Move(i),&s.f),
					Some(Hit::Destination(_)|Hit::Travel)=>return false,
					Some(Hit::Cancel)=>request(Action::Back,&s.f),
				Some(Hit::Secondary) if !s.f.vendor.is_empty()=>request(Action::Vendor,&s.f),
					_=>{}
				}
				return true;
			}
			if VENDOR.contains(x, y) && !s.f.vendor.is_empty() {
				request(Action::Vendor, &s.f);
			} else if let Some(i) = hit(s, x, y) {
				if i == s.f.selected { return false; }
				request(Action::Move(i), &s.f);
			} else if SELECT.contains(x, y) {
				// Physical left click = Confirm in menu_keys::RETAIL. Let retail run
				// mission readiness checks, timers and its own transition callback.
				return false;
			}
			true
		}
		WindowEvent::MouseWheel{delta,..} if s.flight.is_some()=>{
			use winit::event::MouseScrollDelta;
			let dy=match delta{MouseScrollDelta::LineDelta(_,y)=>*y,MouseScrollDelta::PixelDelta(v)=>v.y as f32};
			if dy!=0.{
				let i=s.f.selected.saturating_add_signed(if dy>0.{-1}else{1}).min(s.f.rows.len()-1);
				if i!=s.f.selected{request(Action::Move(i),&s.f);}
			}
			true
		}
		WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed
			&& event.physical_key == PhysicalKey::Code(KeyCode::KeyF) && !s.f.vendor.is_empty() => {
			if !event.repeat { request(Action::Vendor, &s.f); }
			true
		}
		_ => false,
	}
}
