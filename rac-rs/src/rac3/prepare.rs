//! [PC] `rac3-play.exe --prepare`: builds the shaders of the installed game without a visible window and ends (the launcher runs it while the packs
//! are still being downloaded). The graphics driver keeps finished shaders per program path, so it must be this exe at its final place; the next
//! start then takes seconds (only one program of this name may run: a second one gets an empty store). What it needs of `data`: the look folder, maps\maps.tsv and every maps\NN\{lights.bin, materials.tsv}. Lines on stdout:
//! `notes\launcher\our notes` section 3, step `shaders`. Exit code 0 = everything is there.
//! The launcher stops it with the file `<root>\generated\prepare.stop`: the group that is being built is finished (6 s at most), our own cache is
//! saved, the file is deleted, exit code 3. The next run goes on where this one ended.
use rac_engine::viewer::{Gpu, compile_progress as progress};
use std::io::Write;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, channel};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

fn say(line: std::fmt::Arguments) {
	let mut o = std::io::stdout().lock();
	let _ = writeln!(o, "{line}");
	let _ = o.flush();
}

/// The first four steps come before the number of groups is known (81 of 385 s in the measured first start): they are the first 20 %, and while a
/// long one runs the number creeps on, one in 8 s, never into the next step.
fn percent(done: usize, total: usize, step_secs: u64) -> usize {
	if total == 0 {
		return done.min(3) * 5 + (step_secs / 8).min(4) as usize;
	}
	20 + (done * 80 / total).min(80)
}

#[derive(Default)]
struct Prepare {
	window: Option<Arc<Window>>,
	requests: Option<Receiver<Box<dyn FnOnce() + Send>>>,
	worker: Option<std::thread::JoinHandle<()>>,
	told: Option<(Instant, usize)>,
	/// The first steps done, and since when.
	early: Option<(usize, Instant)>,
	ok: bool,
	/// The second stage runs: what a new player needs at once is built, `@ready shaders` is said. Its number of jobs.
	rest: Option<usize>,
	/// Everything is built: since when the driver's folder has this size.
	quiet: Option<(u64, Instant, Instant)>,
	/// [P91 BODY-SCAN] Opens the bodies' page files once, beside the wait for the driver's folder.
	pages: Option<std::thread::JoinHandle<()>>,
	/// Groups done when the stop was asked for, and when.
	stop: Option<(usize, Instant)>,
}

fn stop_file() -> Option<std::path::PathBuf> {
	rac_engine::install_root().ok().map(|r| r.join("generated").join("prepare.stop"))
}

impl ApplicationHandler for Prepare {
	fn resumed(&mut self, el: &ActiveEventLoop) {
		if self.window.is_some() {
			return;
		}
		let mut a = Window::default_attributes().with_title("Ratchet & Clank 3").with_visible(false).with_active(false);
		// The size the game will open with: some targets and pipelines go by it.
		if let Some(s) = crate::pc_display::start_size(el) {
			a = a.with_inner_size(s);
		}
		#[cfg(windows)]
		{
			use winit::platform::windows::WindowAttributesExtWindows;
			a = a.with_skip_taskbar(true);
		}
		let w = match el.create_window(a) {
			Ok(w) => Arc::new(w),
			Err(e) => {
				eprintln!("rac3: prepare: no window: {e}");
				el.exit();
				return;
			}
		};
		progress::start();
		let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
		rac_engine::viewer::registry::LATER_THREADS.store((cores / 2).clamp(1, 8), std::sync::atomic::Ordering::Relaxed);
		let (tx, rx) = channel();
		let build = Gpu::begin_loading(w.clone(), tx);
		self.requests = Some(rx);
		self.window = Some(w);
		self.worker = std::thread::Builder::new()
			.name("studio-render".into())
			.stack_size(24 << 20)
			.spawn(move || {
				eprintln!("rac3: prepare: the renderer is being built");
				let g = build();
				eprintln!("rac3: prepare: the renderer is there, shaders ready: {}", rac_engine::viewer::registry::ready());
				// Never dropped: on a laptop this thread never came back after the last shader. Which step hung is not known; nobody
				// waits for it any more, `about_to_wait` asks the shader list itself.
				std::mem::forget(g);
			})
			.ok();
	}

	fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

	fn about_to_wait(&mut self, el: &ActiveEventLoop) {
		for r in self.requests.iter().flat_map(|r| r.try_iter()) {
			r();
		}
		let (done, total) = match self.rest {
			Some(all) => (all - rac_engine::viewer::registry::later_left().min(all), all),
			None => progress::counts(),
		};
		let now = Instant::now();
		if self.stop.is_none() && stop_file().is_some_and(|f| f.is_file()) {
			self.stop = Some((done, now));
		}
		if self.stop.is_some_and(|(n, t)| done > n || now - t > Duration::from_secs(6)) {
			progress::closing(false);
			progress::closing(true);
			if let Some(f) = stop_file() {
				let _ = std::fs::remove_file(f);
			}
			eprintln!("rac3: prepare: stopped on request at {done}/{total}");
			end(3); // the driver may hold a worker for minutes
		}
		if self.told.is_none_or(|(t, n)| now - t > Duration::from_secs(3) || (n != done && now - t > Duration::from_millis(500))) {
			if total == 0 && self.early.is_none_or(|(n, _)| n != done) {
				self.early = Some((done, now));
			}
			match self.rest {
				Some(all) => say(format_args!("@step shaders {} {done}/{total} -", (done * 100).checked_div(all).unwrap_or(100))),
				None => say(format_args!("@step shaders {} {done}/{total} -", percent(done, total, self.early.map_or(0, |(_, t)| (now - t).as_secs())))),
			}
			self.told = Some((now, done));
		}
		let left = rac_engine::viewer::registry::later_left();
		if self.rest.is_none() {
			if rac_engine::viewer::registry::ready() && !ray_tracing_there() {
				self.rest = Some(0);
				el.exit();
			} else if rac_engine::viewer::registry::ready() {
				self.ok = true;
				say(format_args!("@ready shaders"));
				eprintln!("rac3: prepare: ready to play, {left} jobs left");
				self.rest = Some(left);
				self.told = None;
			} else if self.worker.as_ref().is_none_or(|w| w.is_finished()) {
				eprintln!("rac3: prepare: the renderer ended before its shaders were complete");
				self.rest = Some(0);
				el.exit();
			}
		} else if self.ok && left == 0 {
			// Our own cache first, then the driver's folder: it was still writing 38 s after the last shader on the laptop.
			let (bytes, since, first) = *self.quiet.get_or_insert_with(|| {
				eprintln!("rac3: prepare: everything is built, waiting for the driver's files");
				progress::closing(false);
				progress::closing(true);
				self.pages = rac_engine::texpack::body_mat::open_all();
				(rac_engine::driver_store::bytes(), now, now)
			});
			let b = rac_engine::driver_store::bytes();
			if b != bytes {
				self.quiet = Some((b, now, first));
			} else if now - since > Duration::from_secs(10) && self.pages.as_ref().is_none_or(|p| p.is_finished()) || now - first > Duration::from_secs(90) {
				eprintln!("rac3: prepare: {b} bytes in the driver's folder, the end");
				el.exit();
			}
		}
		el.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(100)));
	}
}

/// The shaders just made are those of the game only with its ray tracing part: false = the look files are not complete, no `@ready`.
fn ray_tracing_there() -> bool {
	use rac_engine::viewer::studio::trace::State;
	let s = rac_engine::viewer::studio::trace::state();
	eprintln!("rac3: prepare: ray tracing {s:?}");
	matches!(s, State::On | State::Off)
}

/// Ends the process without the libraries' own clean-up: NVIDIA's telemetry thread (it comes with DLSS) kept a processor busy for minutes there.
fn end(code: u32) -> ! {
	rac_engine::closing::hard(code)
}

pub fn run() -> ExitCode {
	let t0 = Instant::now();
	if let Some(f) = stop_file() {
		let _ = std::fs::remove_file(f); // left over from an earlier stop
	}
	let mut p = Prepare::default();
	if let Err(e) = EventLoop::new().and_then(|el| el.run_app(&mut p)) {
		eprintln!("rac3: prepare: {e}");
	}
	eprintln!("rac3: prepare: {} after {:.1} s", if p.ok { "complete" } else { "not complete" }, t0.elapsed().as_secs_f32());
	if p.ok {
		say(format_args!("@done shaders"));
		end(0)
	} else {
		if ray_tracing_there() {
			say(format_args!("@fail shaders The graphics card could not be prepared. Please update its driver and try again."));
		} else {
			say(format_args!("@fail shaders Files of the new picture are missing. Please run the setup again."));
		}
		end(4)
	}
}

#[cfg(test)]
mod tests {
	#[test]
	fn the_bar_moves_from_the_start_and_never_back() {
		assert_eq!((super::percent(0, 0, 0), super::percent(0, 0, 60), super::percent(3, 0, 500)), (0, 4, 19));
		assert_eq!((super::percent(4, 0, 0), super::percent(4, 100, 0), super::percent(100, 100, 0)), (15, 23, 100));
	}
}
