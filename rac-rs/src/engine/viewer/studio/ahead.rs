//! Detailed bodies read before they are needed (no retail counterpart). The file of a body was unpacked, checked and taken apart on the render
//! thread in the picture in which the body first came into view: 18 to 110 ms. The pack says which bodies a level has (`want`); one
//! thread of its own reads them, `form` and `file` hand them out once. Not there yet = read on the spot, as before.
use super::{casting, detail};
use rac_formats::mobies::MobyClass;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};

/// Main memory for bodies read ahead that nobody has asked for yet.
const ROOM: usize = 320 << 20;

#[derive(Default)]
struct Shelf {
	/// Counts the levels: work for a level that was left is dropped.
	level: u64,
	bytes: usize,
	forms: HashMap<(PathBuf, u64, bool), detail::Form>,
	files: HashMap<PathBuf, Vec<u8>>,
	/// How often a body was made in this level.
	made: HashMap<(PathBuf, u64, bool), u32>,
}

fn shelf() -> std::sync::MutexGuard<'static, Shelf> {
	static SHELF: OnceLock<Mutex<Shelf>> = OnceLock::new();
	SHELF.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// RAC_TUNE bodies_ahead=1 = on (off until seen in a game).
pub fn on() -> bool {
	crate::devtune::f32("bodies_ahead", 0.) != 0. && super::profile().is_some()
}

/// Another level: what was read for the old one goes.
pub fn level() {
	let mut s = shelf();
	*s = Shelf { level: s.level + 1, ..Shelf::default() };
}

/// This body belongs to the level; it may come into view. Any thread, returns at once.
pub fn want(class: MobyClass) {
	static LINE: OnceLock<Option<Mutex<Sender<(u64, MobyClass)>>>> = OnceLock::new();
	let line = LINE.get_or_init(|| {
		let (to, from) = channel::<(u64, MobyClass)>();
		let work = move || {
			crate::hot::idle();
			for (level, class) in from {
				if shelf().level == level {
					read(level, &class);
				}
			}
		};
		std::thread::Builder::new().name("bodies-ahead".into()).stack_size(8 << 20).spawn(work).ok().map(|_| Mutex::new(to))
	});
	let level = shelf().level;
	if let Some(to) = line {
		let _ = to.lock().unwrap_or_else(|e| e.into_inner()).send((level, class));
	}
}

fn read(level: u64, class: &MobyClass) {
	for (path, id, figure) in detail::equipment_files(class).into_iter().chain(casting::form_file(class)) {
		let key = (path, id, figure);
		{
			let s = shelf();
			if s.level != level || s.bytes > ROOM || s.forms.contains_key(&key) {
				return;
			}
		}
		let Some(form) = detail::Form::parse(class, &key.0, id, figure) else { continue };
		let shell = key.0.with_extension("hull");
		let hull = if figure { crate::slim::read(&shell).ok() } else { None };
		let mut s = shelf();
		if s.level != level {
			return;
		}
		s.bytes += form.bytes() + hull.as_ref().map_or(0, Vec::len);
		s.forms.insert(key, form);
		if let Some(h) = hull {
			s.files.insert(shell, h);
		}
		return;
	}
}

/// The body of this file as `parse` makes it, when it is there; it is given away.
pub(super) fn form(path: &Path, id: u64, figure: bool) -> Option<detail::Form> {
	let mut s = shelf();
	let f = s.forms.remove(&(path.to_path_buf(), id, figure))?;
	s.bytes = s.bytes.saturating_sub(f.bytes());
	Some(f)
}

/// This body was made just now. From the second time on (the game moves the texture words of a film figure whenever it blinks) its form stays
/// here for the next time instead of being unpacked again in a picture of the game. RAC_TUNE form_again=0: off.
pub(super) fn again(path: &Path, id: u64, figure: bool, form: &detail::Form) {
	let mut s = shelf();
	let key = (path.to_path_buf(), id, figure);
	let n = s.made.entry(key.clone()).or_default();
	*n += 1;
	if *n >= 2 && s.bytes <= ROOM && crate::devtune::f32("form_again", 1.) > 0.5 {
		s.bytes += form.bytes();
		s.forms.insert(key, form.clone());
	}
}

/// The bytes of this file, read ahead or now.
pub(super) fn file(path: &Path) -> std::io::Result<Vec<u8>> {
	let mut s = shelf();
	if let Some(b) = s.files.remove(path) {
		s.bytes = s.bytes.saturating_sub(b.len());
		return Ok(b);
	}
	drop(s);
	crate::slim::read(path)
}
