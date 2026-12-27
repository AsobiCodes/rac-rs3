//! [PC] [P89] The first picture of a level (no retail counterpart). A body's textures are read from the game's own drawing, so in the first fields
//! after a load the bodies still come out of the PS2 picture: old figures in the modern world for up to a third of a second
//! The world is shown once no body near the camera waits any more; until then the page or picture before it stays.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Never longer than this many fields of the game from the first picture that could be shown: a body whose textures do not come stays a PS2 one.
/// [P91] Fields, not time: on some loads the second field comes half a second after the first, and a limit of 500 ms was over before any
/// texture could have come (4 of 9 quick loads).
const FIELDS: u64 = 25;
/// Fields a film waits for textures alone.
const FILM_TEXTURES: u64 = 5;
/// And never longer than this if no field comes.
const AT_MOST: Duration = Duration::from_millis(2500);

struct Wait {
	reason: &'static str,
	started: Instant,
	peak: (usize, usize),
	last: u64,
	/// When the first picture could have been shown, and its field.
	since: Option<(Instant, u64)>,
	/// The field in which nothing waited any more. Its picture still holds the game's own drawing of the last ones, the next one does not.
	quiet: Option<u64>,
	/// Not before this many fields: the figures of a film are in the list one or two fields after its first picture.
	least: u64,
}
static WAIT: Mutex<Option<Wait>> = Mutex::new(None);

impl Wait {
	fn new(reason: &'static str, least: u64) -> Self {
		Self { reason, started: Instant::now(), peak: (0, 0), last: 0, since: None, quiet: None, least }
	}

	fn done(&self, field: u64, first: u64, ready: bool) -> bool {
		field.saturating_sub(first) >= self.least && (self.quiet.is_some_and(|q| field > q) || (self.least > 0 && ready))
	}

	fn blocked(&self, field: u64, first: u64, elapsed: Duration, ready: bool) -> bool {
		field.saturating_sub(first) < FIELDS && elapsed < AT_MOST && !self.done(field, first, ready)
	}

	fn report(&self, field: u64, end: &str) {
		if let Some((since, first)) = self.since {
			eprintln!("first picture: field {field}, held back {} ms, reason={} fields={first}..{field} total_ms={} peak_wait_bodies={} peak_wait_pages={} end={end}",
				since.elapsed().as_millis(), self.reason, self.started.elapsed().as_millis(), self.peak.0, self.peak.1);
		}
	}
}

/// A level went into the renderer.
pub(crate) fn level_in() {
	let mut g = WAIT.lock().unwrap_or_else(|e| e.into_inner());
	if let Some(old) = g.replace(Wait::new("level", 0)) {
		old.report(old.last, "level change");
	}
}

/// Only newly published models need a read. The worker gets no reference to game memory.
pub(crate) fn incoming(old: &[Arc<crate::scene::RamClass>], new: &[Arc<crate::scene::RamClass>]) -> Vec<Arc<rac_formats::mobies::MobyClass>> {
	new.iter().enumerate().filter(|(i, c)| old.get(*i).is_none_or(|o| (o.hdr, o.model) != (c.hdr, c.model)))
		.map(|(_, c)| c.class.clone()).collect()
}

/// Every picture of the world: does the game play a film? With the first one the picture before stays until the figures of the film have their new
/// bodies. RAC_TUNE film_first=0: off.
fn film(now: bool, cut: bool) {
	/// The last picture of a film. A camera that leaves the hero for a moment counts as a film too: not again and again within 5 s.
	static LAST: Mutex<Option<Instant>> = Mutex::new(None);
	if !now {
		return;
	}
	let before = LAST.lock().unwrap_or_else(|e| e.into_inner()).replace(Instant::now());
	if before.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) || rac_engine::devtune::f32("film_first", 1.) < 0.5 {
		return;
	}
	let mut g = WAIT.lock().unwrap_or_else(|e| e.into_inner());
	if g.is_none() {
		*g = Some(Wait::new(if cut { "cutscene" } else { "far_view" }, 2));
	}
}

/// Every picture of the world: how many bodies there are, and how many of them wait for their textures or for the pages of their new model
/// [P91]. `field`: the picture's own number, as `holds` gets it (the mobies' is one behind).
pub(crate) fn settle(field: u64, bodies: usize, textures: usize, pages: usize, pending: impl FnOnce() -> (usize, usize)) {
	if let Some(w) = WAIT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
		let (models, images) = pending();
		w.peak = (w.peak.0.max(models), w.peak.1.max(images));
		// Figures of a film that are not in its first view are never drawn by the game, so their textures do not come: not waited for long.
		let long = w.least > 0 && w.since.is_some_and(|s| field.saturating_sub(s.1) >= FILM_TEXTURES);
		let waiting = pages + if long { 0 } else { textures };
		w.quiet = if bodies > 0 && waiting == 0 { w.quiet.or(Some(field)) } else { None };
	}
}

/// Is the first picture of a level still held back?
pub(crate) fn waits() -> bool {
	WAIT.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// A decision belongs to one redraw. A missing packet or failed slot allocation cannot reuse an earlier success.
pub(crate) struct Draw {
	field: u64,
	cut: bool,
	eligible: bool,
	pub slots: bool,
	pub check: bool,
	pub ready: bool,
	pub partial: bool,
}

impl Draw {
	pub fn new(field: u64, cut: bool, eligible: bool) -> Self {
		Self { field, cut, eligible, slots: false, check: false, ready: false, partial: false }
	}

	pub fn begin(&mut self, now: bool) {
		film(now, self.cut);
		if self.eligible && now && WAIT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|w| w.least > 0) {
			self.slots = rac_engine::devtune::f32("film_slots", 1.) > 0.5;
			self.check = rac_engine::devtune::f32("film_ready", 1.) > 0.5;
		}
	}

	/// Reserve a skipped redraw only when both release rules still say to wait.
	pub fn staging(&self, ready: bool) -> bool {
		if !self.slots { return false }
		let g = WAIT.lock().unwrap_or_else(|e| e.into_inner());
		let Some(w) = g.as_ref() else { return false };
		let Some((since, first)) = w.since else { return true };
		// Near the deadline always build a complete picture.
		w.blocked(self.field, first, since.elapsed() + Duration::from_millis(100), ready)
	}

	pub fn holds(&self) -> bool {
		if !self.eligible { return false }
		let mut g = WAIT.lock().unwrap_or_else(|e| e.into_inner());
		let Some(w) = g.as_mut() else { return false };
		let field = self.field;
		w.last = field;
		let (since, first) = *w.since.get_or_insert_with(|| (Instant::now(), field));
		if self.partial || w.blocked(field, first, since.elapsed(), self.ready) {
			return true;
		}
		let done = w.done(field, first, self.ready);
		w.report(field, if !done { "timeout" } else if w.done(field, first, false) { "quiet" } else { "visible" });
		*g = None;
		false
	}
}

#[test]
fn visible_bodies_can_replace_the_quiet_field_only_in_a_film() {
	let mut film = Wait::new("cutscene", 2);
	assert!(!film.done(311, 310, true));
	assert!(film.done(312, 310, true));
	assert!(!Wait::new("level", 0).done(312, 310, true));
	film.quiet = Some(317);
	assert!(!film.done(317, 310, false));
	assert!(film.done(318, 310, false));
}

#[test]
fn staging_ends_at_either_limit_or_on_a_releasable_redraw() {
	let w = Wait::new("far_view", 2);
	assert!(w.blocked(312, 310, Duration::ZERO, false));
	assert!(!w.blocked(312, 310, Duration::ZERO, true));
	assert!(!w.blocked(310, 310, AT_MOST, false));
	assert!(!w.blocked(335, 310, Duration::ZERO, false));
}
