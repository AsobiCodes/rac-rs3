//! Movies in the R&C3 window (port of rac2/host/movie.rs): the game thread waits in the movie hook (movie.rs) while the window
//! plays the movie with the engine's player (engine/fmv: the disc stream, MPEG-2 video, the language's ADPCM track on a sound
//! stream of the window's own) over the whole window (the engine's movie layer), polls retail's skip rule (`movie::Skipper`) with
//! the window's pad each redraw and lets the game go on with "played" or "skipped". Shot runs save every 25th movie frame as
//! DIR/mII_NNNNN.png. RAC3_MOVIES=0 skips every movie in the hook (the window never sees one).

use crate::movie::{self, Request, Skipper};
use rac_engine::audio::Audio;
use rac_engine::fmv::player::Player;
use rac_engine::viewer::Gpu;
use std::sync::atomic::Ordering;

pub(crate) struct Playing {
	player: Player,
	skipper: Skipper,
	/// The run's movie number (shots name its frames by it) and its frames shown so far.
	index: u32,
	frames: u64,
}

/// Debug (scripted runs: no field runs during a movie, so RAC3_PAD cannot press a button): RAC3_FMV_START_AT=N presses Start
/// from movie frame N on, as a player pressing Start.
fn start_at() -> Option<u64> {
	static N: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
	*N.get_or_init(|| std::env::var("RAC3_FMV_START_AT").ok().and_then(|v| v.trim().parse().ok()))
}

/// Debug, the same for the keyboard: RAC3_FMV_KEY_AT=N holds Esc from movie frame N on, through the window's own key table.
fn key_at() -> Option<u64> {
	static N: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
	*N.get_or_init(|| std::env::var("RAC3_FMV_KEY_AT").ok().and_then(|v| v.trim().parse().ok()))
}

/// The window's movie side: the playing movie and the sound device it plays on (opened at the first movie).
#[derive(Default)]
pub(crate) struct MovieHost {
	pub(crate) playing: Option<Playing>,
	audio: Option<Audio>,
	audio_tried: bool,
}

impl MovieHost {
	fn start(&mut self, iso: &str, r: Request) {
		if !self.audio_tried {
			self.audio_tried = true;
			if std::env::var_os("RAC3_NOSOUND").is_none() {
				self.audio = Audio::new();
			}
		}
		eprintln!("rac3-play: movie at sector {} ({} bytes, track {}, skip {:?})", r.lba, r.bytes, r.track, r.skip);
		self.playing = Some(Playing { player: Player::start(iso, &r.movie(), r.lang(), self.audio.as_mut()), skipper: Skipper::new(r.skip), index: movie::counts().0, frames: 0 });
	}

	/// Before the redraw's draw: starts the movie the game asked for, uploads its frame that is due and ends it when it played
	/// out or the pad skipped it. `pad` = the window's packed pad (input.rs). True while a movie is up (the engine draws it over
	/// the frame); `Some(n)` in the second value = frame n was just shown (the caller saves it in a shot run).
	pub(crate) fn step(&mut self, g: &mut Gpu, iso: &str, pad: u64) -> (bool, Option<(u32, u64)>) {
		if let Some(r) = movie::take_request() {
			self.start(iso, r);
		}
		let Some(p) = self.playing.as_mut() else { return (false, None) };
		let mut shown = None;
		g.movie.tv_lines = Some(movie::TV_LINES);
		if let Some(f) = p.player.poll() {
			g.movie.upload(&g.device, &g.queue, &f);
			p.frames += 1;
			shown = Some((p.index, p.frames));
		}
		let mut held = (pad >> 32) as u16;
		if start_at().is_some_and(|n| p.frames >= n) {
			held |= 0x800;
		}
		if let Some(n) = key_at() {
			let keys = (p.frames >= n).then_some(winit::keyboard::KeyCode::Escape).into_iter().collect();
			held |= crate::input::poll_std(&keys, [false; 5], None, false).0;
		}
		let skip = p.skipper.poll(held);
		if skip || p.player.finished {
			eprintln!("rac3-play: movie {} after {} frames", if skip { "skipped" } else { "ended" }, p.frames);
			self.playing = None;
			g.movie.clear();
			movie::finish(skip);
			return (false, None);
		}
		(true, shown.filter(|(_, n)| n % 25 == 1))
	}
}

/// The pad value the skipper reads, from the window's shared pad word.
pub(crate) fn pad_now(shared: &crate::shared::Shared) -> u64 {
	shared.pad.load(Ordering::Relaxed)
}
