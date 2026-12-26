//! [PC] [P89] The first picture of a level (no retail counterpart). A body's textures are read from the game's own drawing, so in the first fields
//! after a load the bodies still come out of the PS2 picture: old figures in the modern world for up to a third of a second
//! The world is shown once no body near the camera waits any more; until then the page or picture before it stays.
use std::sync::Mutex;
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
	/// When the first picture could have been shown, and its field.
	since: Option<(Instant, u64)>,
	/// The field in which nothing waited any more. Its picture still holds the game's own drawing of the last ones, the next one does not.
	quiet: Option<u64>,
	/// Not before this many fields: the figures of a film are in the list one or two fields after its first picture.
	least: u64,
}
static WAIT: Mutex<Option<Wait>> = Mutex::new(None);

/// A level went into the renderer.
pub(crate) fn level_in() {
	*WAIT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Wait { since: None, quiet: None, least: 0 });
}

/// Every picture of the world: does the game play a film? With the first one the picture before stays until the figures of the film have their new
/// bodies. RAC_TUNE film_first=0: off.
pub(crate) fn film(now: bool) {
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
		*g = Some(Wait { since: None, quiet: None, least: 2 });
	}
}

/// Every picture of the world: how many bodies there are, and how many of them wait for their textures or for the pages of their new model
/// [P91]. `field`: the picture's own number, as `holds` gets it (the mobies' is one behind).
pub(crate) fn settle(field: u64, bodies: usize, textures: usize, pages: usize) {
	if let Some(w) = WAIT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
		// Figures of a film that are not in its first view are never drawn by the game, so their textures do not come: not waited for long.
		let long = w.least > 0 && w.since.is_some_and(|s| field >= s.1 + FILM_TEXTURES);
		let waiting = pages + if long { 0 } else { textures };
		w.quiet = if bodies > 0 && waiting == 0 { w.quiet.or(Some(field)) } else { None };
	}
}

/// Is the first picture of a level still held back?
pub(crate) fn waits() -> bool {
	WAIT.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Whether this field's picture is held back.
pub(crate) fn holds(field: u64) -> bool {
	let mut g = WAIT.lock().unwrap_or_else(|e| e.into_inner());
	let Some(w) = g.as_mut() else { return false };
	let (since, first) = *w.since.get_or_insert_with(|| (Instant::now(), field));
	let done = w.quiet.is_some_and(|q| field > q) && field >= first + w.least;
	if !done && field.saturating_sub(first) < FIELDS && since.elapsed() < AT_MOST {
		return true;
	}
	eprintln!("first picture: field {field}, held back {} ms{}", since.elapsed().as_millis(), if done { "" } else { ", some bodies still wait" });
	*g = None;
	false
}
