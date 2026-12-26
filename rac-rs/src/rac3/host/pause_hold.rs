//! The selected native page owns its picture even if its first widget isn't
//! ready. The window can show the last complete page across a short gap.
//! Only game-confirmed pages qualify. No keyboard event starts a hold.
use rac_engine::ui::{gpu, page_hold::{within_gap, LastScene, MAX_HOLD}};
use winit::event::{ElementState, WindowEvent};

#[derive(Default)]
pub(super) struct Hold {
	// First owned picture or the last fresh page, never a replay's timestamp.
	at: Option<u64>,
	last: Option<u64>,
	scene: LastScene,
	display_only: bool,
}

impl Hold {
	pub(super) fn display_only(&self)->bool { self.display_only }
	/// True = the native world is drawn under the page (`native`) and the picture is the page's. [b73 M, R3-OLD-UI] The hold itself
	/// also runs without the world (the PS2 picture, no camera yet, the level not native's): `finish` repeats the page there too and
	/// host/screens.rs `step` leaves the retail picture out of an owned frame, so no retail field shows between two modern pages.
	pub fn reserve(&mut self, field: u64, native: bool) -> bool {
        if crate::retail_ui::locked(field) && crate::retail_ui::pages::returning_to_play(field) {
            *self = Self::default();
            return false;
        }
        if crate::retail_ui::locked(field) && (crate::battle_menu::snapshot::chart(field)
            || crate::battle_menu::snapshot::from_chart(field)) {
            // The page supplies every redraw from its stamped facts. Drop the
            // last pause scene both ways, including Missions -> chart -> flight.
            *self = Self::default();
            return native;
        }
		let owned = (crate::pause_root::owned_picture(field) || crate::p2k_box::picture(field)
            || (crate::retail_ui::locked(field) && crate::pause_root::paused()))
			&& !gpu::refused() && crate::modern2_style::style().modern();
		self.begin(field, owned) && native
	}

	fn begin(&mut self, field: u64, owned: bool) -> bool {
		self.display_only = false;
		if !owned || self.last.is_some_and(|last| field < last || field - last > MAX_HOLD) {
			*self = Self::default();
		}
		if !owned {
			return false;
		}
		self.last = Some(field);
		// If a reader has actually failed, return the screen to the game.
		// Keep the expired timestamp so repeated redraws don't rearm it.
		within_gap(&mut self.at, field, MAX_HOLD)
	}

	pub fn finish(&mut self, field: u64, _world: bool, ui: &mut gpu::UiGpu) {
		// [S41] The achievement list is drawn by the pause root: it keeps the hold (and the world under it) alive like any page of the root.
		let list = rac_engine::achievements::is_open() && !rac_engine::achievements::hosted();
		if self.last != Some(field) || rac_engine::ui::is_open() || list {
			return;
		}
		self.present(field, ui);
	}

	fn present(&mut self, field: u64, ui: &mut gpu::UiGpu) {
		if let Some(page) = ui.scene().filter(|p| !p.is_empty()) {
			self.at = Some(field);
			self.scene.record_if_changed(page, ());
		} else if within_gap(&mut self.at, field, MAX_HOLD) {
			// Even the gap before the first complete page has no live controls.
			self.display_only = true;
			if !self.scene.is_empty() {
				ui.set_scene(self.scene.repeat());
			}
		}
	}

	// Before hover, the Options entry rectangle and the game's button map.
	// A PC page can take input between redraws. Always pass releases through.
	pub fn blocks_press(&self, event: &WindowEvent) -> bool {
		self.blocks_unclaimed(event, || {
			rac_engine::ui::is_open() || rac_engine::achievements::is_open()
				|| crate::qm_ask::active() || rac_engine::input::kbm::capturing()
		})
	}

	fn blocks_unclaimed(&self, event: &WindowEvent, claimed: impl FnOnce() -> bool) -> bool {
		self.display_only
			&& matches!(event, WindowEvent::MouseInput { state: ElementState::Pressed, .. } | WindowEvent::MouseWheel { .. })
			&& !claimed()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_engine::ui::prim::{Prim, Rect, Rgba};
	use winit::event::{DeviceId, MouseButton, MouseScrollDelta, TouchPhase};

	fn sample() -> Prim {
		Prim::RRect { rect: Rect::new(1.0, 1.0, 5.0, 5.0), radius: 1.0, fill: Rgba::rgba(1, 2, 3, 1.0), border: None }
	}

	#[test]
	fn first_picture_and_reader_gap_are_owned_without_click_targets() {
		let mut hold = Hold::default();
		let mut ui = gpu::UiGpu::default();
		assert!(hold.begin(20, true));
		hold.present(20, &mut ui);
		assert!(ui.scene().is_none());
		assert!(hold.begin(21, true));
		ui.set_scene(vec![sample()]);
		hold.present(21, &mut ui);
		let mut next = gpu::UiGpu::default();
		assert!(hold.begin(22, true));
		hold.present(22, &mut next);
		assert!(next.scene() == Some(&[sample()][..]));
		assert!(!hold.begin(23, false));
		assert!(hold.scene.is_empty());
	}

	#[test]
	fn held_page_blocks_new_clicks_until_the_next_fresh_draw() {
		let mut hold = Hold::default();
		let button = |state| WindowEvent::MouseInput { device_id: DeviceId::dummy(), state, button: MouseButton::Left };
		let press = button(ElementState::Pressed);
		let release = button(ElementState::Released);
		let wheel = WindowEvent::MouseWheel {
			device_id: DeviceId::dummy(), delta: MouseScrollDelta::LineDelta(0.0, 1.0), phase: TouchPhase::Moved,
		};
		let mut fresh = gpu::UiGpu::default();
		fresh.set_scene(vec![sample()]);
		assert!(hold.begin(20, true));
		hold.present(20, &mut gpu::UiGpu::default());
		assert!(hold.blocks_unclaimed(&press, || false));
		assert!(hold.begin(21, true));
		hold.present(21, &mut fresh);
		assert!(!hold.blocks_unclaimed(&press, || false));
		assert!(hold.begin(22, true));
		hold.present(22, &mut gpu::UiGpu::default());
		assert!(hold.blocks_unclaimed(&press, || false));
		assert!(hold.blocks_unclaimed(&wheel, || false));
		assert!(!hold.blocks_unclaimed(&release, || false));
		assert!(!hold.blocks_unclaimed(&press, || true));
		assert!(!hold.blocks_unclaimed(&wheel, || true));
		assert!(hold.begin(23, true));
		hold.present(23, &mut fresh);
		assert!(!hold.blocks_unclaimed(&press, || false));
		assert!(hold.begin(24, true));
		hold.present(24, &mut gpu::UiGpu::default());
		assert!(!hold.begin(25, false));
		assert!(!hold.blocks_unclaimed(&press, || false));
	}

	#[test]
	fn reader_timeout_never_rearms_until_exit_or_rewind() {
		let mut hold = Hold::default();
		for f in 100..=100 + MAX_HOLD {
			assert!(hold.begin(f, true));
			hold.present(f, &mut gpu::UiGpu::default());
			assert!(hold.display_only);
		}
		assert!(!hold.begin(101 + MAX_HOLD, true));
		hold.present(101 + MAX_HOLD, &mut gpu::UiGpu::default());
		assert!(!hold.display_only);
		assert!(!hold.begin(102 + MAX_HOLD, true));
		hold.scene.record(Some(&[sample()]), ());
		assert!(hold.begin(3, true));
		assert!(hold.scene.is_empty());
		assert!(!hold.begin(4, false));
		assert!(hold.begin(5, true));
	}
}
