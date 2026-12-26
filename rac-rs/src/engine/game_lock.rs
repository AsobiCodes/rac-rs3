//! [PC] One game for one player folder (no retail counterpart). Each game holds the whole memory card and writes all of it: two on one folder lost
//! saves. `<player folder>/game.lock` is open for writing as long as the game may still save; Windows closes it however the game ends.
//! `closing` writes into it that this game is on its way out: a new start then waits for it instead of asking the player at once.
use std::fs::File;
use std::io::{Seek, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

static HELD: Mutex<Option<File>> = Mutex::new(None);

fn open(player: &Path) -> std::io::Result<File> {
	let mut o = std::fs::OpenOptions::new();
	o.write(true).create(true).truncate(false);
	// Reading stays allowed, so that a copy of the folder can be made while the game runs. A second one that wants to write is refused.
	#[cfg(windows)]
	std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 1);
	let f = o.open(player.join("game.lock"))?;
	#[cfg(not(windows))]
	f.try_lock().map_err(std::io::Error::other)?;
	Ok(f)
}

const CLOSING: &[u8] = b"closing";
/// The longest end of a game: its own work, then the driver's shader files (closing.rs).
const END: Duration = Duration::from_secs(60);

fn write(f: &mut File, text: &[u8]) {
	let _ = f.set_len(0).and_then(|_| f.rewind()).and_then(|_| f.write_all(text));
}

/// Somebody else has it open (and not: the folder cannot be written, that is no second game).
fn taken(e: &std::io::Error) -> bool {
	if cfg!(windows) { matches!(e.raw_os_error(), Some(32 | 33)) } else { e.raw_os_error().is_none() }
}

fn wait_for(player: &Path, wait: Duration) -> Option<Result<File, std::io::Error>> {
	let t = Instant::now();
	loop {
		match open(player) {
			Err(e) if taken(&e) => {
				let leaving = std::fs::read(player.join("game.lock")).is_ok_and(|b| b == CLOSING);
				if t.elapsed() >= if leaving { wait.max(END) } else { wait } {
					return None;
				}
				std::thread::sleep(Duration::from_millis(100));
			}
			r => return Some(r),
		}
	}
}

/// True: this process has the folder for itself (from now to its end), or no lock can be made there. False: another game has it, also after `wait`.
pub fn take(player: &Path, wait: Duration) -> bool {
	let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
	if held.is_some() {
		return true;
	}
	match wait_for(player, wait) {
		Some(Ok(mut f)) => {
			write(&mut f, b"");
			*held = Some(f);
		}
		Some(Err(e)) => eprintln!("game lock: {}: {e}, going on without it", player.display()),
		None => return false,
	}
	true
}

/// The window is closed; what is still to be saved is being saved.
pub fn closing() {
	if let Some(f) = HELD.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
		write(f, CLOSING);
	}
}

/// Nothing of the player's folder is written after this but the log: the next start need not wait for the driver.
pub fn release() {
	*HELD.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_second_game_waits_and_gives_up() {
		let base = std::env::temp_dir();
		let d = base.join(format!("game_lock_{}", std::process::id()));
		std::fs::create_dir_all(&d).unwrap();
		let first = wait_for(&d, Duration::ZERO).unwrap().unwrap();
		assert!(wait_for(&d, Duration::from_millis(250)).is_none(), "one game only");
		std::fs::copy(d.join("game.lock"), d.join("copy")).expect("the folder can be copied while the game runs");
		let t = std::thread::spawn(move || {
			std::thread::sleep(Duration::from_millis(300));
			drop(first);
		});
		assert!(wait_for(&d, Duration::from_secs(10)).unwrap().is_ok(), "the child of a quick load gets it when the old game is gone");
		t.join().unwrap();
		assert!(wait_for(&d.join("missing"), Duration::ZERO).unwrap().is_err(), "no folder is no second game");
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn a_new_start_right_after_the_end() {
		let d = std::env::temp_dir().join(format!("game_lock_end_{}", std::process::id()));
		std::fs::create_dir_all(&d).unwrap();
		// Saving is over, the process still waits for the driver.
		assert!(take(&d, Duration::ZERO));
		release();
		let mut old = wait_for(&d, Duration::ZERO).expect("free at once").unwrap();
		// Still saving: longer than a normal start would wait.
		write(&mut old, CLOSING);
		let t = std::thread::spawn(move || {
			std::thread::sleep(Duration::from_millis(900));
			drop(old);
		});
		assert!(take(&d, Duration::from_millis(100)), "it waits for the end");
		t.join().unwrap();
		assert_eq!(std::fs::read(d.join("game.lock")).unwrap(), b"", "this one is not closing");
		assert!(wait_for(&d, Duration::from_millis(250)).is_none(), "a game that plays on is a second game");
		closing();
		assert_eq!(std::fs::read(d.join("game.lock")).unwrap(), CLOSING);
		release();
		let _ = std::fs::remove_dir_all(&d);
	}
}
