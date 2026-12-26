//! [b16 Q2] Quit to Desktop for R&C3 (item 17): every way out (the window's close, Alt+F4, a menu's "Quit to Desktop" row) waits
//! for a memory card save in flight before the game thread ends, so the game's own save is not cut in half.
//!
//! The card on disk is already written safely by the shared oracle (`oracle/src/mc.rs`: temp file + `.bak` + atomic rename, failed
//! writes retried, `flush_pending` at the end of the run). What was lost was the save the game was IN THE MIDDLE OF: retail writes a
//! save over many fields with card files open, and a close ended the game thread at once. Now:
//! 1. window side (host.rs): a close or `rac_engine::quit::take()` releases a playing movie (`movie::abort`), sets `Shared::quit_req`
//!    and keeps drawing; it ends the loop through `rac_engine::quit::quit_app` once the game thread is over, or after `HOST_WAIT`
//!    (then it sets `Shared::quit` itself: the game thread stops at once, as before this package);
//! 2. game side (game.rs): with `quit_req` set the loop ends after the first field whose end has no card file open (`QuitGate`), at
//!    most `CARD_WAIT` fields later; `flush_pending` then runs after the loop as always.

use std::time::Duration;

/// Fields the game thread waits for open card files (6 s at 50 fields a second; a retail save takes far less).
pub const CARD_WAIT: u32 = 300;
/// How long the window waits for the game thread before it ends anyway.
pub const HOST_WAIT: Duration = Duration::from_secs(8);

/// Any thread (the pause / Options "Quit to Desktop" row): asks the window to quit the clean way.
pub fn to_desktop() {
	rac_engine::quit::request();
}

/// The game thread's wait for the memory card after a quit was asked.
#[derive(Default, Debug)]
pub struct QuitGate {
	waited: u32,
}

impl QuitGate {
	/// Called once per field end while a quit is asked: true = end the game loop now (no card file open, or waited `CARD_WAIT`).
	pub fn done(&mut self, card_busy: bool) -> bool {
		if !card_busy || self.waited >= CARD_WAIT {
			if card_busy {
				eprintln!("rac3-play: quit: the memory card is still busy after {} fields; ending anyway", self.waited);
			}
			return true;
		}
		if self.waited == 0 {
			eprintln!("rac3-play: quit: waiting for the memory card save to finish");
		}
		self.waited += 1;
		false
	}
}

/// Window side: whether the window should end now (`over` = the game thread ended, `waited` = time since the quit started).
pub fn host_done(over: bool, waited: Duration) -> bool {
	over || waited >= HOST_WAIT
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn idle_card_quits_at_once() {
		let mut g = QuitGate::default();
		assert!(g.done(false));
	}

	#[test]
	fn busy_card_waits_then_gives_up() {
		let mut g = QuitGate::default();
		for _ in 0..CARD_WAIT {
			assert!(!g.done(true));
		}
		assert!(g.done(true), "after CARD_WAIT fields");
	}

	#[test]
	fn card_freed_ends_the_wait() {
		let mut g = QuitGate::default();
		assert!(!g.done(true));
		assert!(!g.done(true));
		assert!(g.done(false));
	}

	#[test]
	fn host_fallback() {
		assert!(host_done(true, Duration::ZERO));
		assert!(!host_done(false, Duration::from_secs(7)));
		assert!(host_done(false, HOST_WAIT));
	}
}
