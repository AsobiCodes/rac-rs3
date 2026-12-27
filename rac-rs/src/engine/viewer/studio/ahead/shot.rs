//! Film requests and the latest visible models share one idle worker.
pub(super) mod regular;
use rac_formats::mobies::MobyClass;
use regular::{Batch, Ticket};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

type Job = (u64, Vec<Arc<MobyClass>>);

pub fn pages() -> bool {
	crate::devtune::f32("film_pages", 1.) > 0.5 && crate::devtune::f32("body_ahead", 1.) > 0.5
}

pub fn on() -> bool {
	crate::devtune::f32("film_ahead", 1.) > 0.5 || pages()
}

fn film((level, batch): Job) {
	// Start all file requests before parsing the first large mesh.
	if pages() {
		for class in &batch {
			if super::shelf().level != level {
				break;
			}
			crate::texpack::body_mat::expect(super::super::visual_identity(class));
		}
	}
	if crate::devtune::f32("film_ahead", 1.) > 0.5 {
		for class in batch {
			if super::shelf().level != level {
				break;
			}
			super::prefetch(level, &class, true);
		}
	}
}

#[derive(Default)]
struct Mail {
	films: VecDeque<Job>,
	latest: Option<Batch>,
	legacy: Option<SyncSender<Job>>,
	receiver: Option<Receiver<Job>>,
}

enum Work {
	Film(Job),
	Model(Ticket, Arc<MobyClass>),
	Legacy(Receiver<Job>),
}

impl Mail {
	fn film(&mut self, mut job: Job, step: bool) -> bool {
		job.1.truncate(24);
		if !step {
			if let Some(to) = &self.legacy {
				return to.try_send(job).is_ok();
			}
			let (to, from) = sync_channel::<Job>(2);
			let sent = to.try_send(job).is_ok();
			self.receiver = Some(from);
			self.legacy = Some(to);
			return sent;
		}
		// Disconnect a blocking recv when a new order turns regular work on.
		self.legacy = None;
		if self.films.len() == 2 {
			return false;
		}
		self.films.push_back(job);
		true
	}

	fn replace(&mut self, batch: Batch) -> Option<Batch> {
		self.legacy = None;
		self.latest.replace(batch)
	}

	fn next(&mut self) -> Option<Work> {
		if let Some(job) = self.films.pop_front() {
			return Some(Work::Film(job));
		}
		if let Some(from) = self.receiver.take() {
			return Some(Work::Legacy(from));
		}
		let batch = self.latest.as_mut()?;
		let model = batch.models.next()?;
		let work = Work::Model(batch.ticket, model);
		if batch.models.len() == 0 {
			self.latest = None;
		}
		Some(work)
	}
}

fn mail() -> &'static Mutex<Mail> {
	static MAIL: OnceLock<Mutex<Mail>> = OnceLock::new();
	MAIL.get_or_init(Default::default)
}

static READY: Condvar = Condvar::new();

fn receive() -> Work {
	let mut m = mail().lock().unwrap_or_else(|e| e.into_inner());
	loop {
		if let Some(work) = m.next() {
			return work;
		}
		m = READY.wait(m).unwrap_or_else(|e| e.into_inner());
	}
}

fn worker() {
	crate::hot::idle();
	loop {
		match receive() {
			Work::Film(job) => film(job),
			Work::Model(ticket, class) => regular::run(ticket, &class),
			Work::Legacy(from) => {
				while let Ok(job) = from.recv() {
					film(job);
				}
			}
		}
	}
}

fn wake() -> bool {
	static STARTED: OnceLock<bool> = OnceLock::new();
	let started = *STARTED.get_or_init(|| std::thread::Builder::new().name("shot-ahead".into()).stack_size(8 << 20).spawn(worker).is_ok());
	READY.notify_one();
	started
}

pub fn want(batch: Vec<Arc<MobyClass>>) {
	if batch.is_empty() || !on() {
		return;
	}
	let level = match super::store().try_lock() {
		Ok(s) => s.level,
		Err(_) => return,
	};
	let step = regular::enabled();
	let Ok(mut m) = mail().try_lock() else { return };
	let sent = m.film((level, batch), step);
	drop(m);
	if sent && !wake() && step {
		regular::disable(regular::field());
	}
}

pub fn want_regular(field: u64, batch: Vec<Arc<MobyClass>>) {
	if batch.is_empty() || !regular::enabled() {
		return;
	}
	let label = regular::label(field, "regular");
	let _queue = crate::viewer::framecsv::events::event("form_queue", &label, batch.len().min(4));
	let level = match super::store().try_lock() {
		Ok(s) => s.level,
		Err(_) => {
			regular::reject(field, batch.len(), "busy shelf");
			return;
		}
	};
	let batch = Batch::new(level, field, batch);
	let Ok(mut m) = mail().try_lock() else {
		regular::reject(field, batch.models.len(), "busy");
		return;
	};
	let old = m.replace(batch);
	drop(m);
	if let Some(old) = old {
		regular::reject(old.ticket.field, old.models.len(), "superseded");
	}
	if !wake() {
		regular::disable(field);
	}
}

pub fn cancel_regular() {
	regular::cancel();
	let old = mail().try_lock().ok().and_then(|mut m| m.latest.take());
	if let Some(old) = old {
		regular::reject(old.ticket.field, old.models.len(), "cancelled");
	}
}
