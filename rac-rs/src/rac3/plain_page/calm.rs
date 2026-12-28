//! [PC] One body, one look. A detailed body in the PS2 mesh's page layout has new parts with a finish of their own (their places lie outside
//! the page) beside parts that still wear the game's small picture: smooth plates next to blurred stains on the same robot. Where no page was
//! made for the body, its mesh gets a copy of that picture with the faint stains and noise smoothed away; what stands out (lamps, stripes,
//! panel lines, edges) stays. The game's PS2 mesh keeps the picture as it is.
use super::{From, Page, Plain, Set, Turn, GROUP};
use rac_engine::gsfull::layer_repl::Repl;
use rac_formats::level::Texture;
use rac_formats::mesh::Mesh;
use rac_formats::mobies::KEY_MASK;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

/// Widest colour step (0..1) that still counts as a stain.
const STAIN: f32 = 0.11;
/// Larger pictures were drawn anew: nothing to smooth.
const LARGEST: usize = 1024 * 1024;
fn as_it_is(t: &Texture) -> bool {
	t.w * t.h > LARGEST || t.w < 8 || t.h < 8 || t.rgba.len() != t.w * t.h
}

fn on_page(mesh: &Mesh, f: &[u32; 3]) -> bool {
	mesh.uvs.get(f[0] as usize).is_some_and(|uv| uv[1] > -9.)
}

/// Has `mesh` both kinds of parts, each more than a trifle?
fn mixed(mesh: &Mesh) -> bool {
	let page = mesh.faces.iter().filter(|(_, f)| on_page(mesh, f)).count();
	let all = mesh.faces.len();
	page * 20 >= all && (all - page) * 5 >= all
}

/// A page on its way to the smoothed one. The work on a page of 1024 x 1024 takes about a second: it is done beside the game, the page as it is
/// serves until then. RAC_TUNE calm_ahead=0: the picture waits for it, as before.
pub(super) struct Calming {
	job: Option<Job>,
	/// The packs' page has come (or there is none): this job is the last one.
	last: bool,
}
/// So many pages at a time: a map that opens with ten new bodies leaves the game its processor.
const AT_ONCE: usize = 2;
static BUSY: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// Nobody waits for the page any more (the map was left, a better page came): its job gives its place free at once.
struct Stop(Arc<AtomicBool>);
impl Drop for Stop {
	fn drop(&mut self) {
		let _held = BUSY.0.lock().unwrap_or_else(|e| e.into_inner()); // no job is between its look at the mark and its sleep
		self.0.store(true, Relaxed);
		BUSY.1.notify_all();
	}
}
struct Job(std::thread::JoinHandle<Texture>, Stop);

fn start(t: Texture) -> Option<Job> {
	launch(move || t)
}

fn launch(source: impl FnOnce() -> Texture + Send + std::panic::UnwindSafe + 'static) -> Option<Job> {
	let mark = Arc::new(AtomicBool::new(false));
	let stop = mark.clone();
	let none = || Texture { w: 0, h: 0, rgba: Vec::new() };
	let job = std::thread::Builder::new().name("calm-page".into()).spawn(move || {
		rac_engine::hot::idle();
		let free = BUSY.0.lock().unwrap_or_else(|e| e.into_inner());
		let mut busy = BUSY.1.wait_while(free, |n| *n >= AT_ONCE && !stop.load(Relaxed)).unwrap_or_else(|e| e.into_inner());
		if stop.load(Relaxed) {
			return none();
		}
		*busy += 1;
		drop(busy);
		let t = std::panic::catch_unwind(move || smooth(source(), &stop));
		*BUSY.0.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
		BUSY.1.notify_all();
		t.unwrap_or_else(|_| none())
	}).ok()?;
	Some(Job(job, Stop(mark)))
}
fn copy(t: &Texture) -> Texture {
	Texture { w: t.w, h: t.h, rgba: t.rgba.clone() }
}
/// A calm page polls its own slot even when the unsmoothed picture was
/// just installed. Use that copy only after matching every source byte.
fn shared(k: u32, tex: &rac_engine::viewer::gpu::plan64::Images, old: Option<u32>) -> Result<Arc<Texture>, Repl> {
	let name = rac_engine::texpack::prepared::moby_name(k).ok_or(Repl::None)?;
	let previous = old.and_then(|key| tex.get(&key).map(|t| (key, t)));
	rac_engine::gsfull::layer_repl::shared_named(&name, tex.handle(&k), previous)
}

/// One field of a page that is being smoothed. The finished page, and whether nothing more comes.
pub(super) fn follow(p: &Page, c: &mut Calming, tex: &rac_engine::viewer::gpu::plan64::Images) -> (Option<Arc<Texture>>, bool) {
	if !c.last {
		let next = if let From::Level(k) = p.from && rac_engine::devtune::f32("paint_live", 0.) > 0.5 {
			shared(k, tex, Some(p.key))
		} else {
			match p.from.page(Set::Calm) {
				Some(Repl::Done(mut t)) => {
					if let Some(old) = tex.get(&p.key) {
						rac_engine::texpack::veil::keep(p.key, old, &mut t);
					}
					Ok(Arc::new(t))
				}
				state => Err(state.unwrap_or(Repl::None)),
			}
		};
		match next {
			Err(Repl::Pending) => {}
			Ok(t) => {
				if as_it_is(&t) {
					c.job = None;
					return (Some(t), true);
				}
				let job = match Arc::try_unwrap(t) {
					Ok(t) => start(t),
					Err(t) => launch(move || copy(&t)),
				};
				(c.job, c.last) = (job, true);
			}
			Err(_) => c.last = true,
		}
	}
	if c.job.as_ref().is_some_and(|j| !j.0.is_finished()) {
		return (None, false);
	}
	let page = c.job.take().and_then(|Job(j, _stop)| j.join().ok()).filter(|t| !t.rgba.is_empty());
	(page.map(Arc::new), c.last)
}

/// Smooths what differs little from its surroundings; the picture repeats at its edges.
pub(super) fn calm(t: Texture) -> Texture {
	smooth(t, &AtomicBool::new(false))
}
/// Once `stop` is set the result is of no use to anybody.
fn smooth(mut t: Texture, stop: &AtomicBool) -> Texture {
	let (w, h) = (t.w, t.h);
	if as_it_is(&t) {
		return t;
	}
	let mut a: Vec<[f32; 3]> = t.rgba.iter().map(|c| [c[0], c[1], c[2]].map(|v| v as f32 / 255.)).collect();
	let near = -0.5 / (STAIN * STAIN);
	let steps = [1, 2, 4, 8, 2, 1].map(|s| s * (w.min(h) / 128).max(1));
	for step in steps {
		let mut b = a.clone();
		for y in 0..h {
			if stop.load(Relaxed) {
				return t;
			}
			for x in 0..w {
				let c = a[y * w + x];
				let (mut sum, mut weight) = ([0f32; 3], 0f32);
				for dy in 0..5 {
					for dx in 0..5 {
						let at = (y + 2 * h + dy * step - 2 * step) % h * w + (x + 2 * w + dx * step - 2 * step) % w;
						let q = a[at];
						let d = (0..3).map(|k| (q[k] - c[k]).powi(2)).sum::<f32>();
						let g = [1., 4., 6., 4., 1.][dx] * [1., 4., 6., 4., 1.][dy] * (d * near).exp();
						(0..3).for_each(|k| sum[k] += q[k] * g);
						weight += g;
					}
				}
				b[y * w + x] = sum.map(|v| v / weight);
			}
		}
		a = b;
	}
	for (o, c) in t.rgba.iter_mut().zip(&a) {
		(0..3).for_each(|k| o[k] = (c[k] * 255. + 0.5) as u8);
	}
	t
}

impl Plain {
	/// For the detailed mesh of the body `id` after `give`: pages that `give` has set stay.
	pub fn give_calm(&mut self, id: u64, mesh: &mut Mesh, gs: &HashMap<u32, u64>, level: impl Fn(u32) -> Option<Texture>, tex: &mut rac_engine::viewer::gpu::plan64::Images) {
		let _span = rac_engine::viewer::profile::span("body_calm");
		if super::quick::on() {
			if rac_engine::devtune::f32("calm_pages", 1.) < 0.5 { return; }
			let mut count = 0;
			for &(material, f) in &mesh.faces {
				if (material & KEY_MASK) >> 16 == GROUP { return; }
				count += usize::from(on_page(mesh, &f));
			}
			if count * 20 < mesh.faces.len() || (mesh.faces.len() - count) * 5 < mesh.faces.len() { return; }
			let mut own = super::quick::Remap::default();
			for i in 0..mesh.faces.len() {
				let (material, f) = mesh.faces[i];
				if !on_page(mesh, &f) { continue; }
				let k = material & KEY_MASK;
				if let Some(n) = own.get(k, || {
					if gs.contains_key(&k) { None } else { self.calm_key(k, &level, tex) }
				}) {
					mesh.faces[i].0 = material & 0xf << 24 | n;
				}
			}
			let n = own.assigned();
			if n > 0 { eprintln!("studio: body {id:016x}: new parts beside the game's picture, {n} pages smoothed for it"); }
			return;
		}
		if rac_engine::devtune::f32("calm_pages", 1.) < 0.5 || !mixed(mesh) || mesh.faces.iter().any(|f| (f.0 & KEY_MASK) >> 16 == GROUP) {
			return;
		}
		let mut own: HashMap<u32, Option<u32>> = HashMap::new();
		for i in 0..mesh.faces.len() {
			let (k, f) = mesh.faces[i];
			let k = k & KEY_MASK;
			if !on_page(mesh, &f) || gs.contains_key(&k) {
				continue; // pictures the game changes in play are left alone
			}
			let n = *own.entry(k).or_insert_with(|| self.calm_key(k, &level, tex));
			if let Some(n) = n {
				mesh.faces[i].0 = mesh.faces[i].0 & 0xf << 24 | n;
			}
		}
		if own.values().any(|n| n.is_some()) {
			eprintln!("studio: body {id:016x}: new parts beside the game's picture, {} pages smoothed for it", own.values().flatten().count());
		}
	}

	fn calm_key(&mut self, k: u32, level: &impl Fn(u32) -> Option<Texture>, tex: &mut rac_engine::viewer::gpu::plan64::Images) -> Option<u32> {
		if let Some(p) = self.pages.get(&(Set::Calm, k)) {
			return Some(p.key);
		}
		if rac_engine::gsfull::texreq_name::under_key(k).is_some() {
			return None; // drawn anew for a detailed body: not the game's picture
		}
		let from = From::Level(k);
		let live = self.private_body.is_none() && rac_engine::devtune::f32("paint_live", 0.) > 0.5;
		let next = if live {
			shared(k, tex, None)
		} else {
			match from.page(Set::Calm) {
				Some(Repl::Done(t)) => Ok(Arc::new(t)),
				state => Err(state.unwrap_or(Repl::None)),
			}
		};
		let (page, done) = match next {
			Ok(t) => (t, true),
			Err(Repl::Pending) => (Arc::new(level(k)?), false),
			Err(_) => (Arc::new(level(k)?), true),
		};
		let key = GROUP << 16 | (self.pages.len() as u32 + 1).min(0xffff);
		let ahead = self.private_body.is_none() && rac_engine::devtune::f32("calm_ahead", 1.) > 0.5;
		let bare = as_it_is(&page);
		let (job, page) = if ahead && !bare && super::quick::on() {
			// Publish the original immediately. The existing worker copies
			// pixels only after it has a smoothing slot, never while waiting.
			let read = page.clone();
			(launch(move || copy(&read)), page)
		} else {
			let job = if ahead && !bare { start(copy(&page)) } else { None };
			(job, page)
		};
		// Nothing to smooth: finished, or only the packs' page is waited for.
		if job.is_some() || ahead && bare && !done {
			self.calming.insert(key, Calming { job, last: done });
			tex.share(key, page);
			self.pages.insert((Set::Calm, k), Page { key, from, set: Set::Calm, turn: Turn::new(false, false, None), name: None, worn: true });
			return Some(key);
		}
		if live && bare {
			tex.share(key, page);
		} else {
			let page = Arc::try_unwrap(page).unwrap_or_else(|p| copy(&p));
			tex.insert(key, calm(page));
		}
		self.pages.insert((Set::Calm, k), Page { key, from, set: Set::Calm, turn: Turn::new(done, false, None), name: None, worn: true });
		Some(key)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn stains_go_and_stripes_stay() {
		let mut rgba = Vec::new();
		for i in 0..64 * 64 {
			let v = if i % 64 >= 32 { 230u8 } else if i % 2 == 0 { 70 } else { 80 };
			rgba.push([v, v, v, 128]);
		}
		let t = calm(Texture { w: 64, h: 64, rgba });
		let at = |x: usize| t.rgba[20 * 64 + x][0] as i32;
		assert!((at(10) - at(11)).abs() <= 2 && (at(40) - 230).abs() <= 2 && at(16) < 90);
		assert_eq!(t.rgba[0][3], 128);
	}
}
