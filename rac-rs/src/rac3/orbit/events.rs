//! Window-local pointer coordinates only. The underlying menu still resolves every click.
use rac_engine::ui::{MouseButton, MouseEvent, UiKey, orbit::Orbit};
use winit::{
	event::{ElementState, MouseButton as Button, MouseScrollDelta, WindowEvent},
	keyboard::{KeyCode, PhysicalKey},
};

pub fn route(o: &mut Orbit, win: (u32, u32), event: &mut WindowEvent) -> bool {
	if !o.active() || !super::enabled() {
		return false;
	}
	match event {
		WindowEvent::Focused(false) => o.cancel(),
		WindowEvent::CursorMoved { position, .. } => {
			let (x, y) = (position.x as f32, position.y as f32);
			if o.mouse(win, MouseEvent::Move { x, y }) {
				return true;
			}
			let (a, b) = o.remap(win, x, y);
			position.x = a as f64;
			position.y = b as f64;
		}
		WindowEvent::MouseInput { button: Button::Left, state, .. } => {
			let button = MouseButton::Left;
			if *state == ElementState::Released {
				return o.mouse(win, MouseEvent::Up { button });
			}
			if let Some((x, y)) = o.pointer() {
				return o.mouse(win, MouseEvent::Down { button, x, y });
			}
		}
		WindowEvent::KeyboardInput { event: k, .. } => {
			let a = match k.physical_key {
				PhysicalKey::Code(KeyCode::BracketLeft) => UiKey::Left,
				PhysicalKey::Code(KeyCode::BracketRight) => UiKey::Right,
				_ => return false,
			};
			return o.key(a, k.state == ElementState::Pressed);
		}
		WindowEvent::MouseWheel { delta, .. } if super::owner::current() == super::Owner::Grid => {
			let d = match delta {
				MouseScrollDelta::LineDelta(_, y) => *y,
				MouseScrollDelta::PixelDelta(pos) => pos.y as f32 / 36.,
			};
			if d != 0.
				&& let Some(i) = o.scroll(win, d.signum() as i32)
			{
				super::grid::request(super::grid::Req::Cell(i, false));
				return true;
			}
		}
		_ => {}
	}
	false
}
