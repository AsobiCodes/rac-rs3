//! The title's sign: its clock (once per start of the program), the keys that skip it, its pictures.
use rac_engine::{
	ui::{
		kit::Scale,
		orbit::{Page, front, sign::Sign},
		prim::Prim,
	},
	viewer::Gpu,
};
use std::{sync::Mutex, time::Instant};
use winit::event::{ElementState, WindowEvent};

struct Front {
	sign: Sign,
	since: Instant,
	row: usize,
}
static FRONT: Mutex<Option<Front>> = Mutex::new(None);

/// Window thread: the title page `row` is selected on.
pub fn title(g: &Gpu, row: usize, prims: &mut Vec<Prim>, p: &mut Page) {
	let mut guard = FRONT.lock().unwrap_or_else(|e| e.into_inner());
	let f = guard.get_or_insert_with(|| Front { sign: Sign::default(), since: Instant::now(), row });
	let (pressed, _) = crate::modern_open::page_pad();
	if f.row != row || (pressed != 0 && f.since.elapsed().as_millis() > 250) {
		f.sign.skip();
	}
	let (w, h) = g.win_size();
	let new = front::title(prims, p, Some(super::gear::TITLE), &mut f.sign, f.since.elapsed().as_secs_f32(), &Scale::fit(w, h));
	if !new.is_empty() {
		crate::icons::put_models(new);
	}
}
/// Any key or button of the window ends the movement; the event goes on to the menu.
pub fn event(e: &WindowEvent) {
	let pressed = match e {
		WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,
		WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,
		_ => false,
	};
	if pressed && let Some(f) = FRONT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
		f.sign.skip();
	}
}
