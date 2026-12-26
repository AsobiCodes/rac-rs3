//! [PC] [P88 LOADING] How long a field lasts (no retail counterpart). The game loads a level over some 470 fields, most of them waiting for a disc
//! that answers at once here: 9 of Florana's 40 seconds with an idle processor. While our loading page covers the whole picture the same fields
//! run up to `SPEED` times as fast; nothing of the game is skipped. The sound's timeline moves itself back into place (spumix.rs `LIVE_SLACK`).
//! `RAC_TUNE load_speed=1` = as before.
use rac_engine::ui::orbit::passage::Phase;
use std::cell::RefCell;
use std::time::{Duration, Instant};

const SPEED: f32 = 4.;
/// [062 TRAVEL] The fields after the game's own card, still under our page (`RAC_TUNE cover_speed=1` = at their usual time).
const COVERED: f32 = 8.;

struct Page {
	phase: Phase,
	fields: u32,
	since: Instant,
}
thread_local!(static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) });

/// One line per phase of a loading page: its fields and its real time.
fn note(now: Option<Phase>) {
	PAGE.with_borrow_mut(|p| {
		if let (Some(old), Some(n)) = (p.as_mut(), now) && old.phase == n {
			old.fields += 1;
			return;
		}
		if let Some(old) = p.take() {
			eprintln!("load: page {:?}: {} fields in {:.1} s", old.phase, old.fields, old.since.elapsed().as_secs_f32());
		}
		*p = now.map(|phase| Page { phase, fields: 1, since: Instant::now() });
	});
}

/// One line per stretch of fields under the page: how many and their real time.
fn cover_note(on: bool) {
	thread_local!(static RUN: std::cell::Cell<Option<(u32, Instant)>> = const { std::cell::Cell::new(None) });
	RUN.with(|r| match (r.get(), on) {
		(None, true) => r.set(Some((1, Instant::now()))),
		(Some((n, t)), true) => r.set(Some((n + 1, t))),
		(Some((n, t)), false) => {
			r.set(None);
			eprintln!("load: {n} fields under the page in {:.1} s", t.elapsed().as_secs_f32());
		}
		_ => {}
	});
}

/// Sleeps to the next field slot; too far behind: runs on from now.
pub(crate) fn pace(next: &mut Instant, field: u64, dt: Duration) {
	let page = crate::orbit_passage::loading_phase(field);
	note(page);
	let speed = rac_engine::devtune::f32("load_speed", SPEED).max(1.);
	// The flight between two planets (Transit) keeps its time: it has sound of its own. A film holds the fields anyway (movie.rs).
	let faster = rac_engine::devtune::f32("cover_speed", COVERED);
	let covered = faster > 1. && !matches!(page, Some(Phase::Transit(_))) && crate::orbit_passage::covered(field);
	cover_note(covered);
	let dt = if covered { dt.div_f32(speed.max(faster)) } else if matches!(page, Some(Phase::Load(_))) || crate::upgrade::big::hurry() { dt.div_f32(speed) } else { dt };
	*next += dt;
	let now = Instant::now();
	if *next > now {
		std::thread::sleep(*next - now);
	} else if now - *next > dt * 5 {
		*next = now;
	}
}
