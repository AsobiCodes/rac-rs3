//! [PC] The console's whole picture of a field, drawn BESIDE the same field's overlay (the split view's left half): the overlay pipe runs only
//! the effects and the HUD, so a second VIF1 + VU1 stage and a second GS front end run the whole display list, and a third thread has the
//! graphics card draw it (crate::gsfine; nothing is read back). Three stages, so that each has a field's 20 ms for itself. Seeded from the overlay pipe's VU1 and local memory at the first field asked for, as after a quick
//! load; when the last one is through, the threads and all they hold go. Never made when nobody asks: one lock a field.
//! The picture is the buffer the field was drawn into, not the one the TV shows: the game copies that one a field later, so this one shows the
//! same moment as the overlay of the same field. Without the game's HUD when the pack hands a rule (gs/strip.rs).
use super::gs::Gs;
use super::ovl_pipe::{FieldIn, GsPipe};
use super::pipe::{Field, Pipe};
use super::vu1::Vu1;
use crate::gsfine::{self, FinePic, Shown, Work};
use crate::retail_layer::Policy;
use ee_oracle::gs::Job;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const N: usize = 8;
/// The overlay's picture waits so long for its neighbour; after that the field is shown without it.
const PATIENCE: Duration = Duration::from_millis(80);

/// The pipe's shared state (`GsPipe::beside`).
#[derive(Default)]
pub struct Beside {
	/// By field: asked for, and the rule that names the pieces of the game's own picture (None: its HUD stays in).
	want: [Mutex<Option<(u64, Option<Policy>)>>; N],
	/// The fields on their way, and those that are through (None inside: no world in it).
	state: Mutex<(VecDeque<u64>, VecDeque<(u64, Option<FinePic>)>)>,
	news: Condvar,
	/// The card's programs are being made: no picture before that.
	making: AtomicBool,
	/// ps2_log=1: nanoseconds of the VU1, GS and card stages, the overlay's wait and how often it was in vain.
	cost: Mutex<[u64; 5]>,
}

const STEPS: [&str; 4] = ["vu1", "gs", "card", "the overlay waited"];
const LOG: u64 = 100;

impl Beside {
	/// Game thread, before field `field` is sent.
	pub fn want(&self, field: u64, on: bool, own: Option<Policy>) {
		*self.want[field as usize % N].lock().unwrap_or_else(|e| e.into_inner()) = on.then_some((field, own));
	}

	/// The first picture still waits for the card's programs (seconds, once on a PC).
	pub fn making(&self) -> bool {
		self.making.load(Ordering::Relaxed)
	}

	fn cost(&self, step: usize, t: Instant) {
		self.cost.lock().unwrap_or_else(|e| e.into_inner())[step] += t.elapsed().as_nanos() as u64;
	}

	fn log(&self, n: u64) {
		if n % LOG == 0 {
			let c = std::mem::take(&mut *self.cost.lock().unwrap_or_else(|e| e.into_inner()));
			if crate::devtune::f32("ps2_log", 0.0) > 0.5 {
				let t: Vec<String> = STEPS.iter().zip(c).map(|(n, c)| format!("{n} {:.1}", c as f64 / 1e6 / LOG as f64)).collect();
				eprintln!("ps2 beside: ms a field: {}; {} fields without a picture in time", t.join(", "), c[4]);
			}
		}
	}

	fn wanted(&self, field: u64) -> Option<Option<Policy>> {
		self.want[field as usize % N].lock().unwrap_or_else(|e| e.into_inner()).filter(|w| w.0 == field).map(|w| w.1)
	}

	fn state(&self) -> std::sync::MutexGuard<'_, (VecDeque<u64>, VecDeque<(u64, Option<FinePic>)>)> {
		self.state.lock().unwrap_or_else(|e| e.into_inner())
	}

	fn put(&self, field: u64, pic: Option<FinePic>) {
		let mut s = self.state();
		s.0.retain(|&f| f != field);
		s.1.push_back((field, pic));
		while s.1.len() > 3 {
			s.1.pop_front();
		}
		self.news.notify_all();
	}

	/// The threads ended: nobody waits for them.
	fn over(&self) {
		*self.state() = Default::default();
		self.news.notify_all();
	}

	/// The overlay's GS stage: the picture beside `field`, None when it was not asked for or shows no world.
	pub(super) fn take(&self, field: u64) -> Option<FinePic> {
		let (mut s, t) = (self.state(), Instant::now());
		loop {
			if let Some(i) = s.1.iter().position(|p| p.0 == field) {
				self.cost(3, t);
				return s.1.remove(i).and_then(|p| p.1);
			}
			if !s.0.contains(&field) {
				return None;
			}
			let Some(left) = PATIENCE.checked_sub(t.elapsed()) else {
				self.cost(3, t);
				self.cost.lock().unwrap_or_else(|e| e.into_inner())[4] += 1;
				return None;
			};
			s = self.news.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
		}
	}
}

/// VU1's data and program memory as bytes, and where the local memory will come from.
type Seed = (Vec<u8>, Vec<u8>, Receiver<Vec<u8>>);
struct Asked {
	field: FieldIn,
	own: Option<Policy>,
	seed: Option<Seed>,
}

/// The overlay's VU1 stage: hands each asked field over.
#[derive(Default)]
pub(super) struct Feeder {
	tx: Option<SyncSender<Asked>>,
	kit: Option<gsfine::Warm>,
}

impl Feeder {
	/// Before the overlay runs `inp`. Some: the GS stage owes its local memory as it is before this field.
	pub fn feed(&mut self, sh: &Arc<GsPipe>, vu: &Vu1, inp: &FieldIn) -> Option<SyncSender<Vec<u8>>> {
		let Some(own) = sh.beside.wanted(inp.field) else {
			if self.tx.take().is_some() || self.kit.take().is_some() {
				self.kit = None;
				sh.beside.making.store(false, Ordering::Relaxed);
				eprintln!("ps2 beside: ends with field {}", inp.field);
			}
			return None;
		};
		if inp.jobs.is_empty() {
			return None;
		}
		let (mut seed, mut owed) = (None, None);
		if self.tx.is_none() {
			let kit = gsfine::Warm::ready(&mut self.kit); // the first time on a PC the card needs seconds
			if sh.beside.making.swap(kit.is_none(), Ordering::Relaxed) != kit.is_none() || kit.is_some() {
				eprintln!("ps2 beside: field {}: {}", inp.field, if kit.is_some() { "begins" } else { "waits for the card's programs" });
			}
			let kit = kit?;
			let (d, m) = super::ovl_snap::vu1_bytes(vu);
			let (vtx, vrx) = sync_channel(1);
			(self.tx, seed, owed) = (start(kit, sh.clone()), Some((d, m, vrx)), Some(vtx));
		}
		sh.beside.state().0.push_back(inp.field);
		let field = FieldIn { field: inp.field, jobs: copy(&inp.jobs), crtc: inp.crtc, overlay: false, grab: None, space: false };
		if self.tx.as_ref().is_none_or(|t| t.send(Asked { field, own, seed }).is_err()) {
			self.tx = None; // the threads are gone (another fineness, a lost card): begun anew with the next field
			sh.beside.over();
			return None;
		}
		owed
	}
}

fn copy(jobs: &[Job]) -> Vec<Job> {
	jobs.iter().map(|j| match j {
		Job::Vif1(w, m, d) => Job::Vif1(w.clone(), m.clone(), *d),
		Job::Gif(q, d) => Job::Gif(q.clone(), *d),
	}).collect()
}

/// What the GS stage sends the card's: the card's share, made anew with a seed, or a field.
enum Card {
	New(Box<gsfine::Beside>),
	Field(Work, Option<Shown>, u64),
}

/// The three stages; they end when the sender goes.
fn start(kit: gsfine::Warm, sh: Arc<GsPipe>) -> Option<SyncSender<Asked>> {
	let (tx, rx) = sync_channel::<Asked>(1);
	let (ftx, frx) = sync_channel::<(Field, Option<Policy>, Option<Receiver<Vec<u8>>>)>(1);
	let big = |name: &str| std::thread::Builder::new().name(name.into()).stack_size(64 << 20);
	let (ctx, crx) = sync_channel::<Card>(1);
	let (back, empty) = sync_channel::<Work>(4);
	let (sv, sg) = (sh.clone(), sh.clone());
	big("beside-vu1").spawn(move || {
		let mut pipe = None;
		while let Ok(a) = rx.recv() {
			let mut vram = None;
			if let Some((d, m, v)) = a.seed {
				(pipe, vram) = (Some(Pipe::with(&d, &m)), Some(v));
			}
			let Some(p) = pipe.as_mut() else { break };
			let t = Instant::now();
			let mut f = p.process(a.field.jobs, a.field.crtc);
			sv.beside.cost(0, t);
			f.field = a.field.field;
			if ftx.send((f, a.own, vram)).is_err() {
				break;
			}
		}
	}).ok()?;
	big("beside-gs").spawn(move || {
		let mut on: Option<Gs> = None;
		while let Ok((f, own, vram)) = frx.recv() {
			if let Some(v) = vram {
				let Ok(v) = v.recv() else { break };
				let mut g = Gs::new(v.clone(), 0);
				let Some(card) = gsfine::Beside::new(&kit, &mut g, v) else { break };
				if ctx.send(Card::New(Box::new(card))).is_err() { break }
				on = Some(g);
			}
			let Some(g) = on.as_mut() else { break };
			let t = Instant::now();
			empty.try_iter().for_each(|s| g.fine_give(s));
			let world = raster(g, &f, own);
			let Some(s) = g.fine_take() else { break };
			sg.beside.cost(1, t);
			if ctx.send(Card::Field(s, world, f.field)).is_err() { break }
		}
		sg.beside.over();
	}).ok()?;
	big("beside-card").spawn(move || {
		let (mut card, mut n) = (None, 0u64);
		while let Ok(w) = crx.recv() {
			match (w, card.as_mut()) {
				(Card::New(c), _) => card = Some(c),
				(Card::Field(s, shown, field), Some(c)) => {
					let t = Instant::now();
					let Some(pic) = c.field(&s, shown) else { break };
					let _ = back.try_send(s);
					sh.beside.cost(2, t);
					sh.beside.put(field, pic);
					n += 1;
					sh.beside.log(n);
				}
				_ => break,
			}
		}
		sh.beside.over();
	}).ok()?;
	Some(tx)
}

/// `pipe::raster` without the game's HUD; the buffer the world was drawn into, None in a field without a world.
fn raster(g: &mut Gs, f: &Field, own: Option<Policy>) -> Option<Shown> {
	let last = super::overlay::last_world_seg(&f.segs);
	let width = f.crtc.dispfb.iter().map(|d| (d >> 9 & 0x3f) as u32).max().unwrap_or(0);
	let mut world = None;
	for (i, seg) in f.segs.iter().enumerate() {
		let end = f.segs.get(i + 1).map_or(f.qs.len(), |s| s.0 as usize);
		let after = i as i64 > last && seg.1 != 1;
		(g.path, g.prog, g.hud) = (seg.1, seg.2, after);
		g.beside(own.filter(|_| after), width);
		f.qs[seg.0 as usize..end].iter().for_each(|&q| g.gif(q));
		if seg.1 == 1 && end > seg.0 as usize {
			world = g.drawn_into(width).or(world);
		}
	}
	world.filter(|_| crate::viewer::no_world::field_draws_world(&f.segs))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn nobody_waits_for_a_field_that_was_not_asked_for() {
		let b = Beside::default();
		let t = Instant::now();
		assert!(b.take(7).is_none() && t.elapsed() < PATIENCE);
		b.want(7, true, None);
		assert!(b.wanted(7).is_some() && b.wanted(15).is_none());
		b.want(7, false, None);
		assert!(b.wanted(7).is_none());
		b.state().0.push_back(9);
		b.put(9, None);
		assert!(b.take(9).is_none() && b.state().0.is_empty());
	}
}
