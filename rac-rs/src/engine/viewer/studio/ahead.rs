//! Bodies read before their first use. A miss always uses the synchronous reader.
use super::{casting, detail};
use crate::viewer::{framecsv::events, profile};
use rac_formats::mobies::MobyClass;
use shot::regular::{self, Ticket};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;
pub mod shot;

const ROOM: usize = 320 << 20;
const STEP_ROOM: usize = 32 << 20;
type Key = (PathBuf, u64, bool);

#[derive(Default)]
struct Shelf {
	level: u64,
	bytes: usize,
	forms: HashMap<Key, detail::Form>,
	files: HashMap<PathBuf, Vec<u8>>,
	made: HashMap<Key, u32>,
	step: Cache,
}

#[derive(Default)]
struct Cache {
	epoch: regular::Epoch,
	bytes: usize,
	forms: HashMap<Key, Entry>,
	files: HashMap<PathBuf, Vec<u8>>,
}

struct Entry {
	field: u64,
	ready: Instant,
	form: detail::Form,
	hull: Option<Vec<u8>>,
}

struct Prepared {
	key: Key,
	form: detail::Form,
	hull: Option<Vec<u8>>,
}

impl Prepared {
	fn bytes(&self) -> usize {
		self.form.bytes() + self.hull.as_ref().map_or(0, Vec::len)
	}
}

impl Shelf {
	fn reset_step(&mut self, epoch: regular::Epoch) -> Cache {
		std::mem::replace(&mut self.step, Cache { epoch, ..Cache::default() })
	}

	fn fits(&self, cost: usize) -> bool {
		cost <= ROOM.saturating_sub(self.bytes + self.step.bytes)
	}

	fn occupied(&self, key: &Key) -> bool {
		self.forms.contains_key(key) || self.made.contains_key(key) || self.step.forms.contains_key(key)
	}

	fn publish(&mut self, t: Ticket, p: Prepared) -> Result<(), &'static str> {
		if t.level != self.level || !t.live() {
			return Err("expired");
		}
		if self.step.epoch != t.epoch {
			self.reset_step(t.epoch);
		}
		if self.occupied(&p.key) {
			return Err("late");
		}
		let cost = p.bytes();
		if !self.fits(cost) || self.step.bytes + cost > STEP_ROOM {
			return Err("limit");
		}
		if p.hull.is_some() {
			let path = p.key.0.with_extension("hull");
			if self.files.contains_key(&path) || self.step.files.contains_key(&path) {
				return Err("hull");
			}
		}
		if !t.live() {
			return Err("expired");
		}
		self.step.bytes += cost;
		self.step.forms.insert(p.key, Entry { field: t.field, ready: Instant::now(), form: p.form, hull: p.hull });
		Ok(())
	}

	fn take_step(&mut self, key: &Key) -> Option<Entry> {
		if self.step.epoch != regular::Epoch::now() {
			return None;
		}
		let mut e = self.step.forms.remove(key)?;
		self.step.bytes -= e.form.bytes();
		if let Some(hull) = e.hull.take() {
			self.step.files.insert(key.0.with_extension("hull"), hull);
		}
		Some(e)
	}

	fn discard(&mut self, key: &Key) -> Option<Entry> {
		let e = self.step.forms.remove(key)?;
		self.step.bytes -= e.form.bytes() + e.hull.as_ref().map_or(0, Vec::len);
		Some(e)
	}
}

fn store() -> &'static Mutex<Shelf> {
	static SHELF: OnceLock<Mutex<Shelf>> = OnceLock::new();
	SHELF.get_or_init(Default::default)
}

fn shelf() -> MutexGuard<'static, Shelf> {
	store().lock().unwrap_or_else(|e| e.into_inner())
}

fn access(step: bool) -> Option<MutexGuard<'static, Shelf>> {
	if step { store().try_lock().ok() } else { Some(shelf()) }
}

/// RAC_TUNE bodies_ahead=1 = on (off until seen in a game).
pub fn on() -> bool {
	crate::devtune::f32("bodies_ahead", 0.) != 0. && super::profile().is_some()
}

/// Another level: what was read for the old one goes.
pub fn level() {
	shot::cancel_regular();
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
					prefetch(level, &class, false);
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

fn prefetch(level: u64, class: &MobyClass, shot: bool) {
	let Ok(p) = read(level, class, shot, None) else { return };
	let cost = p.bytes();
	let shell = p.key.0.with_extension("hull");
	let step = regular::enabled();
	let mut s = shelf();
	if s.level != level || (shot && (s.forms.contains_key(&p.key) || s.made.contains_key(&p.key))) {
		return;
	}
	if (step || shot) && s.bytes + cost > ROOM {
		return;
	}
	// Never deny a film its room because of speculative models.
	let epoch = regular::Epoch::now();
	let evicted = (s.step.bytes != 0 && (s.step.epoch != epoch || !s.fits(cost))).then(|| s.reset_step(epoch));
	if step && s.step.forms.contains_key(&p.key) {
		return;
	}
	s.bytes += cost;
	s.forms.insert(p.key, p.form);
	if let Some(h) = p.hull {
		s.files.insert(shell, h);
	}
	drop(s);
	drop(evicted);
}

fn read(level: u64, class: &MobyClass, shot: bool, ticket: Option<Ticket>) -> Result<Prepared, &'static str> {
	let check = || if ticket.is_none_or(Ticket::live) { Ok(()) } else { Err("expired") };
	check()?;
	let equipment = detail::equipment_files(class);
	check()?;
	for key in equipment.into_iter().chain(casting::form_file(class)) {
		check()?;
		{
			let s = access(ticket.is_some()).ok_or("busy shelf")?;
			if s.level != level {
				return Err("expired");
			}
			if s.bytes > ROOM {
				return Err("limit");
			}
			if shot && s.made.contains_key(&key) {
				return Err("late");
			}
			if s.forms.contains_key(&key) {
				return Err("cached");
			}
			if s.step.epoch == regular::Epoch::now() {
				if s.step.forms.contains_key(&key) {
					return Err("cached");
				}
				if ticket.is_some() && s.step.bytes >= STEP_ROOM {
					return Err("limit");
				}
			}
		}
		check()?;
		let Some(form) = detail::Form::parse(class, &key.0, key.1, key.2) else { continue };
		check()?;
		let hull = if key.2 {
			let shell = key.0.with_extension("hull");
			if ticket.is_none() || crate::slim::size(&shell).is_ok_and(|n| (40..=8_388_608).contains(&n)) {
				check()?;
				crate::slim::read(&shell).ok()
			} else {
				None
			}
		} else {
			None
		};
		return Ok(Prepared { key, form, hull });
	}
	check()?;
	Err("unavailable")
}

// read_inner calls again immediately after a successful synchronous parse.
thread_local! {
	static SYNC: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(super) fn form(path: &Path, id: u64, figure: bool) -> Option<detail::Form> {
	let key = (path.to_path_buf(), id, figure);
	let step = regular::enabled();
	if step {
		SYNC.set(None);
	}
	let start = (step && profile::on()).then(Instant::now);
	if let Some(mut s) = access(step) {
		if let Some(f) = s.forms.remove(&key) {
			s.bytes = s.bytes.saturating_sub(f.bytes());
			return Some(f);
		}
		if step && let Some(e) = s.take_step(&key) {
			drop(s);
			if let Some(start) = start {
				profile::span_add("form_take_hit", start.elapsed().as_secs_f32() * 1000.);
			}
			regular::hit(e.field, e.ready, e.form.bytes());
			return Some(e.form);
		}
	}
	if step {
		if events::enabled() {
			let label = regular::label(regular::field(), "sync");
			drop(events::event("form_sync", &label, 1));
		}
		SYNC.set(profile::on().then(Instant::now));
	}
	None
}

/// Keep the unbound form from the second build on.
pub(super) fn again(path: &Path, id: u64, figure: bool, form: &detail::Form) {
	let step = regular::enabled();
	if step && let Some(start) = SYNC.take() {
		profile::span_add("form_sync", start.elapsed().as_secs_f32() * 1000.);
	}
	let key = (path.to_path_buf(), id, figure);
	let Some(mut s) = access(step) else {
		// A busy shelf must not admit a late copy of this build.
		shot::cancel_regular();
		return;
	};
	let late = s.discard(&key);
	let n = s.made.entry(key.clone()).or_default();
	*n += 1;
	let repeat = *n >= 2 && s.bytes <= ROOM;
	if !step {
		if repeat && crate::devtune::f32("form_again", 1.) > 0.5 {
			s.bytes += form.bytes();
			s.forms.insert(key, form.clone());
		}
		return;
	}
	let level = s.level;
	let epoch = regular::Epoch::now();
	let keep = repeat && s.bytes + form.bytes() <= ROOM && !s.forms.contains_key(&key);
	drop(s);
	if let Some(e) = late {
		regular::late(e.field);
	}
	if !keep || crate::devtune::f32("form_again", 1.) <= 0.5 {
		return;
	}
	let copy = form.clone();
	let Ok(mut s) = store().try_lock() else { return };
	if level != s.level || epoch != regular::Epoch::now() || s.forms.contains_key(&key) || s.bytes + copy.bytes() > ROOM {
		return;
	}
	let evicted = (!s.fits(copy.bytes())).then(|| s.reset_step(epoch));
	s.bytes += copy.bytes();
	s.forms.insert(key, copy);
	drop(s);
	drop(evicted);
}

pub(super) fn file(path: &Path) -> std::io::Result<Vec<u8>> {
	let step = regular::enabled();
	if let Some(mut s) = access(step) {
		if let Some(b) = s.files.remove(path) {
			s.bytes = s.bytes.saturating_sub(b.len());
			return Ok(b);
		}
		if step
			&& s.step.epoch == regular::Epoch::now()
			&& let Some(b) = s.step.files.remove(path)
		{
			s.step.bytes -= b.len();
			return Ok(b);
		}
	}
	crate::slim::read(path)
}
