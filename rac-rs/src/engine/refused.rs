//! [P83 INSTALL] A file of `data` that is there but cannot be used (too large, wrong form, wrong check number) never turns into a grey pixel or an
//! old model without a word: one log line per file with the reason (`data refused:`), and a list for the loading page. A file that is simply not
//! there is no matter for this module: the readers have their own way out, `install_start.rs report` names missing folders.
use std::cell::RefCell;
use std::path::Path;
use std::sync::Mutex;

static LIST: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

thread_local! {
	/// What a reader with many checks is looking at (`at`).
	static AT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// One line per file, at most 200 files.
pub fn note(file: &Path, reason: &str) {
	let name = file.to_string_lossy().into_owned();
	let mut l = LIST.lock().unwrap_or_else(|e| e.into_inner());
	if l.len() < 200 && !l.iter().any(|(n, _)| *n == name) {
		eprintln!("data refused: {name}: {reason}");
		l.push((name, reason.to_string()));
	}
}

/// `note` when the file is there and gave nothing.
pub fn check<T>(file: &Path, r: Option<T>, reason: &str) -> Option<T> {
	if r.is_none() && crate::slim::is_file(file) {
		note(file, reason);
	}
	r
}

/// [P87] A file of the look folder is not there (or a map has no line in it) and the game takes another way: one line each, always of this form.
pub fn look(file: &str, instead: &str) {
	static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
	let mut s = SAID.lock().unwrap_or_else(|e| e.into_inner());
	if s.len() < 100 && !s.iter().any(|f| f == file) {
		eprintln!("look: MISSING {file}: {instead}");
		s.push(file.to_string());
	}
}

/// The step a long reader is at; `last` gives it for the note when the reader ended without a result.
pub fn at(step: impl Into<String>) {
	AT.with(|a| *a.borrow_mut() = step.into());
}
pub fn last() -> String {
	AT.with(|a| a.borrow().clone())
}

/// For the player's page: how many files were refused (0 = nothing to say).
pub fn count() -> usize {
	LIST.lock().unwrap_or_else(|e| e.into_inner()).len()
}

#[cfg(test)]
mod tests {
	#[test]
	fn a_missing_file_is_no_refusal() {
		let n = super::count();
		assert!(super::check::<()>(std::path::Path::new("no such file"), None, "x").is_none());
		assert_eq!(super::count(), n);
	}
}
