//! Keep disc access, decompression and thumbnail rasterization off the window thread. Only the window thread owns the UI atlas and the
//! GPU scene. One class is one job: the selected model goes before every waiting list picture, and each picture arrives by itself
//! (before, a page waited for the pictures of its whole list, and the selected weapon showed the ammo sign meanwhile).
use super::{ISO, preview::{self, Asset}, vp};
use crate::icons::Img;
use crate::orbit::{companion, film, gear, hero, show};
use std::{
	cell::RefCell,
	collections::{HashMap, HashSet, VecDeque},
	sync::{Arc, Condvar, Mutex, mpsc::{self, Receiver}},
	time::{Duration, Instant},
};

#[derive(Clone, Copy)]
struct Job {
	class: u16,
	orbit: bool,
	selected: bool,
	thumbnail: bool,
}
struct Done {
	job: Job,
	loaded: bool,
	model: Option<Asset>,
	icon: Option<Img>,
	profile: Option<Img>,
}

fn process(reader: &mut Option<preview::Reader>, iso: &str, job: Job) -> Done {
	let class = job.class;
	if job.orbit && (film::BASE..film::BASE + 100).contains(&class) {
		let profile = film::still(iso, class - film::BASE);
		return Done { job, loaded: profile.is_some(), model: None, icon: None, profile };
	}
	if reader.is_none() {
		*reader = preview::Reader::open(iso);
	}
	let mut model = reader.as_mut().and_then(|r| r.for_page(class, job.orbit));
	if job.orbit && let Some(asset) = &mut model {
		if class == gear::TITLE {
			let _ = companion::attach(iso, asset);
		} else {
			gear::mount(class, &mut asset.0);
			show::stand(class, &mut asset.0);
		}
	}
	hero::keep(class, job.selected && job.orbit);
	let pictures = model.as_ref().filter(|_| job.thumbnail);
	let suit = job.orbit && !preview::is_item(class);
	let icon = pictures.and_then(|(mesh, textures)| if suit { show::portrait(mesh, textures) } else {
		// [P89 UI] Detailed equipment carries material codes, no picture places.
		let (faces, maps) = rac_engine::ui::stage3::finish::plain(mesh, textures);
		vp::icon::render(&rac_formats::mesh::Mesh { faces, ..mesh.clone() }, &maps)
	});
	// A suit's list picture is its own colours from the chest up: the outlines of all of them are alike.
	let profile = if suit { icon.clone() } else { pictures.filter(|_| job.orbit).and_then(|(mesh, _)| vp::icon::silhouette(mesh)) };
	Done { job, loaded: model.is_some(), model: model.filter(|_| job.selected), icon, profile }
}

type Line = Arc<(Mutex<VecDeque<Job>>, Condvar)>;
struct Worker {
	line: Line,
	results: Receiver<Done>,
}
impl Worker {
	fn start(iso: &'static str) -> Option<Self> {
		let line = Line::default();
		let (done, results) = mpsc::channel();
		let jobs = line.clone();
		let run = move || {
			let mut reader = None;
			loop {
				let mut wait = jobs.0.lock().unwrap_or_else(|e| e.into_inner());
				let job = loop {
					match wait.pop_front() {
						Some(j) => break j,
						None => wait = jobs.1.wait(wait).unwrap_or_else(|e| e.into_inner()),
					}
				};
				drop(wait);
				if done.send(process(&mut reader, iso, job)).is_err() {
					break;
				}
			}
		};
		std::thread::Builder::new().name("r3-item-art".into()).stack_size(4 << 20).spawn(run).ok()?;
		Some(Self { line, results })
	}
	fn send(&self, job: Job) {
		let mut l = self.line.0.lock().unwrap_or_else(|e| e.into_inner());
		if job.selected {
			l.push_front(job);
		} else {
			l.push_back(job);
		}
		self.line.1.notify_one();
	}
}

#[derive(Default)]
struct Queue {
	worker: Option<Worker>,
	fallback: bool,
	/// Jobs on their way: (class, selected).
	pending: HashSet<(u16, bool)>,
	prepared: HashSet<u16>,
	retry: HashMap<u16, Instant>,
	// Rapid scrolling must not retain an entire second copy of the shop.
	models: VecDeque<(u16, Asset)>,
}

impl Queue {
	fn finish(&mut self, d: Done, images: &mut Vec<(u32, Img)>) {
		let class = d.job.class;
		self.pending.remove(&(class, d.job.selected));
		if !d.loaded {
			if self.retry.insert(class, Instant::now() + Duration::from_secs(5)).is_none() {
				eprintln!("FAULT menu model {class:x} is not on the disc's lists");
			}
			return;
		}
		if d.job.orbit {
			images.extend(d.profile.map(|img| (vp::profile_id(class), img)));
		}
		if self.prepared.insert(class) {
			images.extend(d.icon.map(|img| (vp::preview_id(class), img)));
		}
		if let Some(asset) = d.model.filter(|_| d.job.orbit == crate::modern2_style::orbit()) {
			if self.models.len() >= 3 {
				self.models.pop_front();
			}
			self.models.push_back((class, asset));
		}
	}

	fn drain(&mut self) {
		let mut images = Vec::new();
		while let Some(w) = &self.worker {
			match w.results.try_recv() {
				Ok(d) => self.finish(d, &mut images),
				Err(mpsc::TryRecvError::Empty) => break,
				Err(mpsc::TryRecvError::Disconnected) => {
					self.fallback = true;
					self.pending.clear();
					self.worker = None;
				}
			}
		}
		crate::icons::put_models(images);
	}

	fn submit(&mut self, class: u16, selected: bool) {
		let Some(iso) = ISO.get() else { return };
		let orbit = crate::modern2_style::orbit();
		let drawn = if orbit { rac_engine::ui::images::has(vp::profile_id(class)) } else { self.prepared.contains(&class) };
		if (drawn && !selected) || self.pending.contains(&(class, selected)) || !preview::ready(class) || self.retry.get(&class).is_some_and(|t| *t > Instant::now()) {
			return;
		}
		if self.worker.is_none() && !self.fallback {
			self.worker = Worker::start(iso);
			self.fallback = self.worker.is_none();
		}
		let job = Job { class, orbit, selected, thumbnail: !drawn };
		self.pending.insert((class, selected));
		if let Some(w) = &self.worker {
			w.send(job);
			return;
		}
		// If the system refused the worker: here and now.
		let mut images = Vec::new();
		self.finish(process(&mut None, iso, job), &mut images);
		crate::icons::put_models(images);
	}
}

thread_local! { static QUEUE: RefCell<Queue> = RefCell::new(Queue::default()); }

pub(super) fn prepare(classes: impl Iterator<Item = u16>) {
	QUEUE.with_borrow_mut(|q| {
		q.drain();
		classes.for_each(|c| q.submit(c, false));
	});
}

pub(super) fn selected(class: u16) -> Option<Asset> {
	QUEUE.with_borrow_mut(|q| {
		q.drain();
		if !q.models.iter().any(|(id, _)| *id == class) {
			q.submit(class, true);
		}
		let i = q.models.iter().position(|(id, _)| *id == class)?;
		q.models.remove(i).map(|(_, asset)| asset)
	})
}
