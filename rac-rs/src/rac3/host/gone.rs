//! The window's part of a lost graphics card (rescue.rs, engine viewer/gpu_lost.rs): the game is saved, then a message says what happened, with
//! "Start again" and "Close". The render thread may hang in the driver or have ended with a panic: nothing here waits for it.
use super::*;
use crate::rescue::{self, Saved};
use rac_engine::viewer::gpu_lost::{self, Gone};
use std::sync::mpsc::Receiver;

/// The game thread reaches the end of a field within this (it may stand in a film, a level load or a card save when the picture goes).
const FIELD: Duration = Duration::from_secs(15);
/// The writing of the file after that.
const WRITE: Duration = Duration::from_secs(40);

enum Step { Saving(bool), Asking(Saved, Receiver<bool>) }
pub(super) struct Lost { why: Gone, since: Instant, step: Step }

impl Host {
	/// True: the card is gone and this keeps the window's loop until the player has answered.
	pub(super) fn lost(&mut self, el: &ActiveEventLoop) -> bool {
		if self.closing.is_some() { return false; }
		gpu_lost::pretend(self.shared.field.load(Ordering::Relaxed));
		let Some(mut l) = self.lost.take().or_else(|| self.first()) else { return false };
		let next = match &l.step {
			Step::Saving(asked) => self.saved(*asked, l.since, l.why).map(|s| self.ask(l.why, s)),
			Step::Asking(saved, answer) => match answer.try_recv() {
				Err(std::sync::mpsc::TryRecvError::Empty) => None,
				r => {
					if r == Ok(true) { rescue::start_again(saved); }
					self.told = true;
					self.close();
					return false;
				}
			},
		};
		if let Some(step) = next { l.step = step; }
		self.lost = Some(l);
		el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(30)));
		true
	}

	/// Is it so? Then the save is asked for.
	fn first(&mut self) -> Option<Lost> {
		if self.shared.over.load(Ordering::Relaxed) || self.shared.quit.load(Ordering::Relaxed) || rac_engine::serve::on() { return None; }
		let why = gpu_lost::gone().or_else(|| self.worker.as_ref().filter(|w| w.is_finished()).map(|_| Gone::Errors))?;
		// A test run fails on it, as before.
		if self.hidden && !gpu_lost::pretended() { return None; }
		let field = self.shared.field.load(Ordering::Relaxed);
		eprintln!("rac3: no picture any more ({why:?}) at field {field}, saving the game");
		self.card = None;
		if let Some(w) = &self.window {
			let _ = w.set_cursor_grab(winit::window::CursorGrabMode::None);
			w.set_cursor_visible(true);
		}
		// The game thread must not wait for a picture, a film or a level in the renderer.
		self.shared.no_picture.store(true, Ordering::Release);
		crate::movie::abort();
		let asked = field != 0;
		if asked {
			rescue::ask(why);
			self.shared.save_req.store(true, Ordering::Relaxed);
		}
		Some(Lost { why, since: Instant::now(), step: Step::Saving(asked) })
	}

	/// None: not known yet.
	fn saved(&self, asked: bool, since: Instant, why: Gone) -> Option<Saved> {
		if !asked { return Some(Saved::Nothing); }
		let (pending, writing) = (crate::states::pending(), crate::states::saving());
		let ended = self.shared.over.load(Ordering::Acquire) || self.gs.dead.load(Ordering::Relaxed);
		if writing && since.elapsed() < FIELD + WRITE || pending && !ended && since.elapsed() < FIELD { return None; }
		self.shared.save_req.store(false, Ordering::Relaxed);
		Some(rescue::outcome(rescue::after_save(), crate::mods_omni::at_title(), &crate::states::quick_file(), why))
	}

	/// The game ends behind the message (a save on its memory card is finished first), its sound with it.
	fn ask(&self, why: Gone, saved: Saved) -> Step {
		self.shared.quit_req.store(true, Ordering::Relaxed);
		let (again, l) = (rescue::offer(), crate::l10n::lang().min(4));
		let text = rescue::text(why, &saved, again, l);
		let (tx, rx) = channel();
		if self.hidden {
			eprintln!("rac3: message: {} [{}] saved {saved:?}", text.replace('\n', " "), if again { "Start again / Close" } else { "Close" });
			let _ = tx.send(again && gpu_lost::pretend_again());
		} else {
			let start = again.then_some(rescue::START[l]);
			// Without the thread `tx` goes, and that counts as Close.
			let _ = std::thread::Builder::new().name("lost note".into())
				.spawn(move || tx.send(rac_engine::choice_box::ask(&text, "Ratchet & Clank 3", start, rescue::CLOSE[l])));
		}
		Step::Asking(saved, rx)
	}
}
