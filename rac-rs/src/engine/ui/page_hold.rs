//! [b139 MF, ledger R78 / R62] Game-neutral core of "keep the modern page up while the retail menu changes page or closes". A modern
//! page is drawn only from the facts of the field the game thread read; at a page change, at the close and on retail's transient fields
//! there are no facts for a field while the window still shows a GS picture with the OLD retail page (the picture lags the game by a
//! field or two): one frame of the classic page, or of the modern page over the wrong picture. The game side (pack) keeps one record
//! per retail menu state (`Rec`, built from its own page words) and says which states have a modern twin (`handled`); this file owns
//! the rules: how long a record holds (`keep`, bounded by `MAX_HOLD`), when the picture is behind it (`behind`), whether a frame
//! without the world may hold (`may_keep`) and the close window of a hide switch (`closing_window`). Display only: no game RAM.
//! R&C1 and R&C2 use the records. R&C3 also shares the draw cache and gap deadline.

use super::prim::Prim;

/// One native draw list and the pack data that belong to that exact draw,
/// e.g. its displayed field and preview rectangle. Input and hit testing
/// never travel with the retained picture. Replaying does not refresh its age.
pub struct LastScene<T = ()> {
	draw: Option<(Vec<Prim>, T)>,
}

impl<T> Default for LastScene<T> {
	fn default() -> Self {
		Self::new()
	}
}

impl<T> LastScene<T> {
	pub const fn new() -> Self {
		Self { draw: None }
	}

	/// Call only on a fresh draw. An explicit empty list is a valid draw,
	/// whereas a missing scene invalidates any previous page.
	pub fn record(&mut self, scene: Option<&[Prim]>, meta: T) {
		match (scene, self.draw.as_mut()) {
			(Some(page), Some((prims, old))) => {
				prims.clear();
				prims.extend_from_slice(page);
				*old = meta;
			}
			(Some(page), None) => self.draw = Some((page.to_vec(), meta)),
			(None, _) => self.draw = None,
		}
	}

	/// Hosts that redraw the same page at display rate can reuse the previous
	/// primitives. A fresh reader result still advances its metadata.
	pub fn record_if_changed(&mut self, page: &[Prim], meta: T) {
		if let Some((prims, old)) = self.draw.as_mut() {
			if prims.as_slice() == page {
				*old = meta;
				return;
			}
		}
		self.record(Some(page), meta);
	}

	/// When ownership ends, drop the scene too. It must not reappear after
	/// an unsupported page, a load, or a switch back from Classic.
	pub fn retain_if(&mut self, allowed: impl FnOnce(&T) -> bool) -> Option<(&[Prim], &T)> {
		if !allowed(&self.draw.as_ref()?.1) {
			self.draw = None;
			return None;
		}
		self.draw.as_ref().map(|(p, meta)| (p.as_slice(), meta))
	}

	/// For hosts whose lifetime already tracks ownership. A first gap has no page.
	pub fn repeat(&self) -> Vec<Prim> {
		self.draw.as_ref().map(|(p, _)| p.clone()).unwrap_or_default()
	}

	pub fn is_empty(&self) -> bool {
		self.draw.as_ref().is_none_or(|(p, _)| p.is_empty())
	}
}

/// Inclusive deadline measured from the first unreadable frame. The pack
/// decides which transition ends the gap and clears the timestamp then.
pub fn within_gap(since: &mut Option<u64>, now: u64, limit: u64) -> bool {
	now.saturating_sub(*since.get_or_insert(now)) <= limit
}

/// The longest gap (fields after the last modern draw) a page is kept over a handled page whose reader has no facts.
pub const MAX_HOLD: u64 = 25;

/// A pack's record of the retail menu state as the game thread read it before a field.
pub trait Rec: Copy + PartialEq {
	/// The fields done when this state began (the GS picture of that many fields shows the same RAM).
	fn since(&self) -> u64;
	fn set_since(&mut self, at: u64);
	/// A page a modern reader draws (a short gap of its facts is held).
	fn handled(&self) -> bool;
	/// A live page without a world (the title menu).
	fn live(&self) -> bool;
}

/// This field's record from the previous one and the state `now` read at `at` fields done: `since` stays while everything else stays.
pub fn next_rec<R: Rec>(prev: Option<R>, now: R, at: u64) -> R {
	let zero = |r: R| {
		let mut r = r;
		r.set_since(0);
		r
	};
	match prev {
		Some(m) if zero(m) == zero(now) => m,
		_ => {
			let mut n = now;
			n.set_since(at);
			n
		}
	}
}

/// Whether the kept scene is drawn this display frame: `drawn_at` = fields done at the last modern draw, `rec` = the newest record,
/// `done` = the GS fields done of the picture shown.
pub fn keep<R: Rec>(drawn_at: u64, rec: Option<R>, done: u64) -> bool {
	let Some(m) = rec else { return false };
	if done > drawn_at + MAX_HOLD {
		return false;
	}
	m.handled() || done < m.since() + 2
}

/// The picture of `done` fields does not hold the newest record's page yet (it shows that RAM from `since` + 2 on).
pub fn behind<R: Rec>(cur: Option<R>, done: u64) -> bool {
	cur.is_some_and(|c| done < c.since() + 2)
}

/// Whether the kept page may be drawn on a frame with or without the `world`: always with it; without it only while the newest record
/// is a live page (the title has no world) or an unhandled one (a page change / close, which `keep` lets go once the picture is past it).
pub fn may_keep<R: Rec>(world: bool, rec: Option<R>) -> bool {
	world || rec.is_some_and(|m| m.live() || !m.handled())
}

/// A hide switch's close window: the closing field (`closed_at`, u32::MAX = never) and `tail` fields after it. The retail overlay of
/// those fields still holds the retail page (it is drawn one field after the mode word it goes with) and its slide-out fragments.
pub fn closing_window(closed_at: u32, field: u32, tail: u32) -> bool {
	closed_at != u32::MAX && field.checked_sub(closed_at).is_some_and(|d| d <= tail)
}

/// [b73 M, R3-OLD-UI] The last line against a retail menu frame
/// per display frame the pack says whether a retail menu is in the picture that no modern rule owns (`retail_up`) and
/// whether a modern page was drawn (`drew`). A retail frame up to `MAX_HOLD` fields after the last modern draw is covered: the pack
/// leaves the retail picture out and repeats the last modern scene (a reader's late first field, a page change it does not know
/// yet); a longer one is a page with no modern twin and shows (the retail page takes the input). `log` is true on the first
/// frame of each such run, so the pack names it once. Display only, no game RAM. R&C3 is the first user; R&C1 / R&C2 do not call it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Guard {
	drawn_at: Option<u64>,
	missing: bool,
}

/// One frame's answer of `Guard::step`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuardStep {
	/// Leave the retail menu picture out and repeat the last modern scene.
	pub cover: bool,
	/// First frame of a retail-menu run without a modern page: the pack logs it.
	pub log: bool,
}

impl Guard {
	pub const fn new() -> Guard {
		Guard { drawn_at: None, missing: false }
	}

	/// `field` = the GS field of the picture shown (it never goes back within a run; a quick load may rewind it: then nothing is
	/// covered until the next modern draw).
	pub fn step(&mut self, field: u64, retail_up: bool, drew: bool) -> GuardStep {
		if drew {
			*self = Guard { drawn_at: Some(field), missing: false };
			return GuardStep::default();
		}
		if !retail_up {
			self.missing = false;
			return GuardStep::default();
		}
		let cover = self.recent(field);
		let log = !self.missing;
		self.missing = true;
		GuardStep { cover, log }
	}

	/// The last modern draw is at most `MAX_HOLD` fields before `field`.
	pub fn recent(&self, field: u64) -> bool {
		self.drawn_at.is_some_and(|d| field >= d && field - d <= MAX_HOLD)
	}
}

/// A modern page that owns the picture
/// before its reader has facts (retail's opening dims: the page record exists, its widget is filled a few fields later) drew
/// nothing, so the window showed the bare world with the game's HUD left out (1..3 fields per opening [C pictures b73M2p_*]). These
/// prims are the page's empty frame for those fields (the 2.0 navy scrim + steel frame, Modern 1.0's shell scrim): the modern look
/// starts on the first owned field, the rows follow with the facts. Game-neutral; a pack bounds it (`OPENING_MAX` fields).
pub fn opening_prims() -> Vec<Prim> {
	use super::kit::{shell::SHELL_SCRIM, skin2};
	let mut out = Vec::new();
	if super::skin::v2() {
		skin2::scrim(&mut out);
		skin2::frame_window(&mut out);
	} else {
		out.push(Prim::RRect { rect: super::prim::Rect::new(-5000.0, -5000.0, 10000.0, 10000.0), radius: 0.0, fill: SHELL_SCRIM, border: None });
	}
	out
}

/// The longest run (fields) of `opening_prims` before a page's first facts: retail's opener lasts 2..4 fields.
pub const OPENING_MAX: u64 = 8;

/// [b139 MF2, R78] How long (ms) a menu page that appears out of an attract / Press Start state must stay before it is drawn. Retail
/// raises the root page for ONE field at the Start press and drops it again (the classic menu shows bare boxes for that field [C: b139
/// MF2 cold title run, f302, Classic and Modern alike]); a modern page for that one field is a flash.
pub const ENTER_MS: u64 = 40;

/// Tracks a live page that came up from nothing: `step` says whether it has stood long enough to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Enter {
	was: bool,
	at: u64,
}

impl Enter {
	pub const fn new() -> Enter {
		Enter { was: false, at: 0 }
	}

	/// `live` = a drawable page is up this frame, `now` = a millisecond clock. True = draw it (a page that stays up from before, or one
	/// that has stood `ENTER_MS`); false = it is brand new: draw neither the modern nor the classic page yet.
	pub fn step(&mut self, live: bool, now: u64) -> bool {
		if live && !self.was {
			self.at = now;
		}
		self.was = live;
		!live || now.saturating_sub(self.at) >= ENTER_MS
	}

	/// The page ended (the attract state is back): the next page is new again.
	pub fn reset(&mut self) {
		self.was = false;
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[derive(Clone, Copy, PartialEq, Debug)]
	struct T {
		page: u32,
		since: u64,
		handled: bool,
		live: bool,
	}
	impl Rec for T {
		fn since(&self) -> u64 {
			self.since
		}
		fn set_since(&mut self, at: u64) {
			self.since = at;
		}
		fn handled(&self) -> bool {
			self.handled
		}
		fn live(&self) -> bool {
			self.live
		}
	}
	fn t(page: u32, handled: bool, live: bool) -> T {
		T { page, since: 0, handled, live }
	}

	#[test]
	fn scene_and_metadata_change_together_and_replay_never_refreshes_the_field() {
		let mut last = LastScene::new();
		assert!(last.is_empty() && last.repeat().is_empty());
		last.record(Some(&[Prim::ClipPop, Prim::ClipPop]), 11);
		last.record(Some(&[Prim::ClipPop]), 12);
		let mut copy = last.repeat();
		copy.clear();
		for _ in 0..2 {
			let (page, field) = last.retain_if(|at| *at == 12).unwrap();
			assert_eq!(page, &[Prim::ClipPop]);
			assert_eq!(*field, 12);
		}
		assert!(last.retain_if(|_| false).is_none());
		assert!(last.retain_if(|_| true).is_none());
	}

	#[test]
	fn unchanged_scene_advances_metadata_and_a_changed_scene_replaces_it() {
		let mut last = LastScene::new();
		last.record_if_changed(&[Prim::ClipPop], 11);
		last.record_if_changed(&[Prim::ClipPop], 12);
		assert_eq!(last.retain_if(|at| *at == 12).unwrap().0, &[Prim::ClipPop]);
		last.record_if_changed(&[Prim::ClipPop, Prim::ClipPop], 13);
		assert_eq!(last.retain_if(|at| *at == 13).unwrap().0.len(), 2);
	}

	#[test]
	fn an_empty_draw_is_distinct_from_no_draw() {
		let mut last = LastScene::new();
		last.record(Some(&[]), ());
		assert!(last.is_empty() && last.retain_if(|_| true).is_some());
		last.record(Some(&[Prim::ClipPop]), ());
		last.record(None, ());
		assert!(last.retain_if(|_| true).is_none());
	}

	#[test]
	fn reader_gap_does_not_slide_and_clock_rewind_does_not_underflow() {
		let mut start = None;
		assert!(within_gap(&mut start, 10, 4));
		assert!(within_gap(&mut start, 3, 4));
		assert!(within_gap(&mut start, 14, 4));
		assert!(!within_gap(&mut start, 15, 4));
		start = None;
		assert!(within_gap(&mut start, 16, 4));
	}

	#[test]
	fn since_stays_while_the_state_stays() {
		let a = next_rec(None, t(2, true, false), 40);
		assert_eq!(a.since, 40);
		assert_eq!(next_rec(Some(a), t(2, true, false), 41).since, 40);
		assert_eq!(next_rec(Some(a), t(3, true, false), 61).since, 61);
	}

	#[test]
	fn a_handled_gap_is_held_and_bounded_an_unhandled_one_two_fields() {
		let h = Some(T { since: 61, ..t(3, true, false) });
		assert!(keep(60, h, 60 + MAX_HOLD) && !keep(60, h, 61 + MAX_HOLD));
		let c = Some(T { since: 451, ..t(11, false, false) });
		assert!(keep(450, c, 452) && !keep(450, c, 453));
		assert!(!keep::<T>(10, None, 11));
	}

	#[test]
	fn behind_and_may_keep() {
		let r = Some(T { since: 101, ..t(3, true, false) });
		assert!(behind(r, 102) && !behind(r, 103) && !behind::<T>(None, 5));
		assert!(may_keep(true, r) && !may_keep(false, r) && !may_keep::<T>(false, None));
		assert!(may_keep(false, Some(t(2, true, true))) && may_keep(false, Some(t(0, false, false))));
	}

	#[test]
	fn a_new_page_waits_enter_ms_and_a_standing_one_does_not() {
		let mut e = Enter::default();
		assert!(e.step(false, 0), "no page: nothing to hold");
		assert!(!e.step(true, 100) && !e.step(true, 100 + ENTER_MS - 1), "new page held");
		assert!(e.step(true, 100 + ENTER_MS) && e.step(true, 5000), "settled page drawn");
		e.reset();
		assert!(!e.step(true, 6000), "a page after a reset is new");
		let mut f = Enter::default();
		assert!(!f.step(true, 10) && f.step(false, 20) && !f.step(true, 30), "a 1-field blip never draws");
	}

	#[test]
	fn the_closing_window_is_the_closing_field_and_the_tail() {
		assert!(!closing_window(u32::MAX, 5, 3));
		assert!(closing_window(90, 90, 3) && closing_window(90, 93, 3) && !closing_window(90, 94, 3) && !closing_window(90, 89, 3));
	}

	#[test]
	fn the_guard_covers_a_short_retail_run_after_a_modern_draw_and_logs_each_run_once() {
		let mut g = Guard::new();
		assert_eq!(g.step(5, true, false), GuardStep { cover: false, log: true }, "no modern draw yet: shown, logged");
		assert_eq!(g.step(6, true, false), GuardStep { cover: false, log: false });
		assert_eq!(g.step(10, true, true), GuardStep::default());
		assert_eq!(g.step(11, true, false), GuardStep { cover: true, log: true });
		assert_eq!(g.step(10 + MAX_HOLD, true, false), GuardStep { cover: true, log: false });
		assert_eq!(g.step(11 + MAX_HOLD, true, false), GuardStep { cover: false, log: false }, "a page with no twin shows");
		assert_eq!(g.step(40, false, false), GuardStep::default());
		assert_eq!(g.step(3, true, false).cover, false, "a rewound field covers nothing");
	}
}
