//! [PC] The game is held (Debug mode, P) and still draws its PS2 picture (no retail counterpart). The console makes a picture only by running a
//! field, so while the free camera moves, or F10 / F1 changes, the SAME field is run again and again and the machine is put back to the held
//! moment after each: the display list comes from the new place, time stands. What keeps its state outside the machine (sound, achievements,
//! upgrade reveal, fast travel, quick saves) does not hear of these fields (game.rs). Not with a mod: its own count of hits and bolts would go on.
//! A field sends the list built in the field BEFORE it (field_lag.rs). So one runs unseen from the moment, with the new camera, and the one after it is
//! shown; what our own picture is made of is the memory after the unseen one (`ram`), the same state. F1 shows the buffer drawn a field before, so
//! there a second one is shown before the machine goes back.
//! A field that did more than play (a card written or open, a film, another level) cannot be taken back: the thread of the game stands inside it, the
//! disk has it. Such a field counts as played and the game is held after it, without a picture from elsewhere (`plain`).
use ee_oracle::Machine;
use rac_engine::devcam::{self, Pose};
use std::sync::atomic::{AtomicBool, Ordering};

/// Fields after the last change: the way of a picture through the pipe, and what a flip of F1 waits for (ps2_view.rs).
const AFTER: u32 = 12;

struct Moment {
	mem: [Vec<u8>; 8],
	/// The card's contents and the level words: what must not have changed.
	mark: (u64, [Option<u32>; 2]),
	clocks: (u64, u32),
	rest: Vec<u8>,
}

impl Moment {
	fn take(m: &Machine) -> Moment {
		let c = &*m.cpu;
		let mem = [&c.mem.ram, &c.mem.spr, &c.mem.vu0d, &c.mem.vu0m, &c.mem.vu1d, &c.mem.vu1m, &c.mem.hw, &c.iop].map(|v| v.to_vec());
		Moment { mark: mark(m), mem, clocks: (c.mem.now, c.mem.rcnt1), rest: ee_oracle::statedyn::write(c) }
	}

	fn put(&mut self, m: &mut Machine) -> Result<(), String> {
		let c = &mut *m.cpu;
		let to = [&mut c.mem.ram, &mut c.mem.spr, &mut c.mem.vu0d, &mut c.mem.vu0m, &mut c.mem.vu1d, &mut c.mem.vu1m, &mut c.mem.hw, &mut c.iop];
		for (t, f) in to.into_iter().zip(&self.mem) {
			t[..].copy_from_slice(f);
		}
		// The compiled code's own wish (to unwind its frames) is of the thread, not of the moment.
		let unwind = c.rec_unwind;
		ee_oracle::statedyn::read(c, &self.rest)?;
		c.rec_unwind |= unwind;
		(c.mem.now, c.mem.rcnt1) = self.clocks;
		self.mark.0 = c.mc.r#gen; // the card was read from the disk again, the same one
		Ok(())
	}
}

fn mark(m: &Machine) -> (u64, [Option<u32>; 2]) {
	(m.cpu.mc.r#gen, [crate::addrs::CUR_LEVEL, crate::addrs::NEXT_LEVEL].map(|a| crate::addrs::u32_at(&m.cpu.mem.ram, a)))
}

/// Nothing but play: the game stands at its wait for the picture again, no film, no card, the same level.
fn plain(m: &Machine, was: &Moment) -> bool {
	m.cpu.pc == m.cpu.vblank_pc && !m.cpu.mc.busy() && !crate::movie::playing() && mark(m) == was.mark
}

#[derive(PartialEq, Clone, Copy)]
struct Seen {
	split: bool,
	ps2: bool,
	from: Option<Pose>,
}

#[derive(Default)]
pub struct Held {
	moment: Option<Moment>,
	seen: Option<Seen>,
	left: u32,
	odd: bool,
	broken: bool,
	/// The memory the shown list was built from.
	ram: Vec<u8>,
}

/// `RAC3_HOLD=A-B` (hidden runs): the game is held from field A of the run and goes on at B.
fn fed() -> Option<(u64, u64)> {
	static F: std::sync::OnceLock<Option<(u64, u64)>> = std::sync::OnceLock::new();
	*F.get_or_init(|| {
		let v = std::env::var("RAC3_HOLD").ok()?;
		let (a, b) = v.split_once('-')?;
		Some((a.parse().ok()?, b.parse().ok()?))
	})
}
pub fn feed(field: u64) {
	if let Some((a, b)) = fed() {
		let n = rac_engine::serve::rel(field);
		if n == a && !devcam::frozen() || n == b && devcam::frozen() {
			devcam::toggle_freeze();
		}
	}
}

/// No PS2 picture from another place while the game is held.
static OUT: AtomicBool = AtomicBool::new(false);
pub fn out() -> bool {
	OUT.load(Ordering::Relaxed)
}

impl Held {
	/// Game thread, the game is held: true = run its next field for the picture alone; `back` follows after it.
	pub fn again(&mut self, m: &Machine, ps2: bool) -> bool {
		let split = rac_engine::splitview::active();
		let now = Seen { split, ps2, from: devcam::pose().filter(|_| split || ps2) };
		let no = self.broken || crate::mods_omni::mods_running() || rac_engine::devtune::f32("held_ps2", 1.0) < 0.5;
		OUT.store(no, Ordering::Relaxed);
		if self.seen.replace(now).is_some_and(|s| s != now) {
			self.left = AFTER;
		}
		if fed().is_some() { self.left = AFTER; } // a hidden run counts by fields
		if no || self.left == 0 || m.cpu.mc.busy() || m.cpu.pc != m.cpu.vblank_pc || crate::movie::playing() {
			return false;
		}
		self.left -= 1;
		if self.moment.is_none() {
			self.moment = Some(Moment::take(m));
			self.odd = false;
			eprintln!("rac3: the game is held, its picture is drawn from the free camera");
		}
		true
	}

	/// Before such a field: the one that builds its list. Its own list, that of the moment, goes nowhere. `field` = the number of the last field.
	/// Err: the machine stopped, nothing may be read from it any more.
	pub fn build(&mut self, m: &mut Machine, field: u64, jobs: &crate::native_hud::Jobs, look: Option<&crate::native::Tracker>, sh: &crate::shared::Shared) -> Result<(), String> {
		if !self.odd {
			m.frame()?;
			self.check(m);
		}
		jobs.skip();
		self.ram.clone_from(&m.cpu.mem.ram);
		if let Some(t) = look {
			t.seen_from(field, &self.ram, sh);
		}
		Ok(())
	}

	/// The field did more than play: the game goes on from here, the moment is given up.
	fn check(&mut self, m: &Machine) {
		if self.moment.as_ref().is_some_and(|s| !plain(m, s)) {
			eprintln!("rac3: the held field was more than play: it counts");
			(self.moment, self.broken) = (None, true);
		}
	}

	/// The memory our picture of such a field is made of.
	pub fn ram(&self) -> &[u8] {
		&self.ram
	}

	/// After such a field: the machine is where it was held.
	pub fn back(&mut self, m: &mut Machine, ps2: bool) {
		self.check(m);
		self.odd = !self.odd;
		if ps2 && self.odd && self.left > 0 && self.moment.is_some() {
			return;
		}
		self.odd = false;
		if let Some(Err(e)) = self.moment.as_mut().map(|s| s.put(m)) {
			eprintln!("rac3: the held moment could not be put back: {e}");
			self.broken = true;
		}
		m.record_sound(); // the sound driver's recorder is the host's (statedyn.rs `read`)
	}

	/// The game goes on (or one step).
	pub fn over(&mut self, m: &mut Machine) {
		if self.odd {
			self.back(m, false);
		}
		if self.seen.take().is_some() {
			(self.moment, self.left, self.broken) = (None, 0, false);
			self.ram = Vec::new();
			OUT.store(false, Ordering::Relaxed);
		}
	}
}
