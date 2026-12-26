//! Keep disc access, decompression and thumbnail rasterization off the window
//! thread. Only the window thread owns the UI atlas and the GPU scene.
use super::{preview::{self, Asset}, vp, ISO};
use crate::icons::Img;
use std::{
	cell::RefCell,
	collections::{HashMap, HashSet, VecDeque},
	sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
	time::{Duration, Instant},
};

struct Job { orbit:bool, classes: Vec<u16>, selected: bool, thumbnails: bool }
struct ResultItem { class: u16, loaded: bool, model: Option<Asset>, icon: Option<Img>, profile: Option<Img>, orbit:bool }
type Batch = Vec<ResultItem>;

fn process(iso: &str, job: Job) -> Batch {
	let mut reader = preview::Reader::open(iso);
	job.classes.into_iter().map(|class| {
		if job.orbit && (crate::orbit::film::BASE..crate::orbit::film::BASE+100).contains(&class){
            let profile=crate::orbit::film::still(iso,class-crate::orbit::film::BASE);
            return ResultItem{class,loaded:profile.is_some(),model:None,icon:None,profile,orbit:true};
        }
        let mut model = reader.as_mut().and_then(|r| r.for_page(class,job.orbit));
        if job.orbit && let Some(asset)=&mut model{
            if class==crate::orbit::gear::TITLE{let _=crate::orbit::companion::attach(iso,asset);}
            else{crate::orbit::gear::mount(class,&mut asset.0);}
        }
		let icon = if job.thumbnails {
			model.as_ref().and_then(|(mesh, textures)| vp::icon::render(mesh, textures))
		} else { None };
		let profile=if job.orbit && job.thumbnails {model.as_ref().and_then(|(mesh,_)|vp::icon::silhouette(mesh))}else{None};
		ResultItem { class, profile, orbit:job.orbit, loaded: model.is_some(), model: if job.selected { model } else { None }, icon }
	}).collect()
}

struct Worker { requests: SyncSender<Job>, results: Receiver<Batch> }

impl Worker {
	fn start(iso: &'static str) -> Option<Self> {
		let (requests, jobs) = mpsc::sync_channel(2);
		let (done, results) = mpsc::sync_channel(2);
		std::thread::Builder::new().name("r3-item-art".into()).stack_size(4 << 20).spawn(move || {
			while let Ok(job) = jobs.recv() {
				if done.send(process(iso, job)).is_err() { break; }
			}
		}).ok()?;
		Some(Self { requests, results })
	}
}

#[derive(Default)]
struct Queue {
	worker: Option<Worker>,
	fallback: bool,
	pending: HashSet<u16>,
	prepared: HashSet<u16>,
	retry: HashMap<u16, Instant>,
	// Rapid scrolling must not retain an entire second copy of the shop.
	models: VecDeque<(u16, Asset)>,
}

impl Queue {
	fn finish(&mut self, completed: Batch, images: &mut Vec<(u32, Img)>) {
		for item in completed {
			let class = item.class;
			self.pending.remove(&class);
			if !item.loaded {
				self.retry.insert(class, Instant::now() + Duration::from_secs(5));
				continue;
			}
			self.retry.remove(&class);
			if item.orbit {
				if let Some(img)=item.profile{images.push((vp::profile_id(class),img));}
			} else if self.prepared.insert(class) {
				if let Some(img) = item.icon { images.push((vp::preview_id(class), img)); }
			}
			if let Some(asset) = item.model.filter(|_|item.orbit==crate::modern2_style::orbit()) {
				if self.models.len() >= 3 { self.models.pop_front(); }
				self.models.push_back((class, asset));
			}
		}
	}

	fn drain(&mut self) {
		let mut images = Vec::new();
		while let Some(w) = &self.worker {
			match w.results.try_recv() {
				Ok(batch) => self.finish(batch, &mut images),
				Err(TryRecvError::Empty) => break,
				Err(TryRecvError::Disconnected) => {
					self.fallback = true;
					self.pending.clear();
					self.worker = None;
				}
			}
		}
		crate::icons::put_models(images);
	}

	fn submit(&mut self, classes: impl Iterator<Item = u16>, selected: bool) {
		let Some(iso) = ISO.get() else { return };
		let mut todo = Vec::new();
		let orbit=crate::modern2_style::orbit();
		for class in classes {
			if (!selected && if orbit {rac_engine::ui::images::has(vp::profile_id(class))}else{self.prepared.contains(&class)}) || self.pending.contains(&class)
				|| !preview::ready(class) || self.retry.get(&class).is_some_and(|t| *t > Instant::now()) { continue; }
			self.pending.insert(class);
			todo.push(class);
		}
		if todo.is_empty() { return; }
		if self.worker.is_none() && !self.fallback {
			self.worker = Worker::start(iso);
			self.fallback = self.worker.is_none();
		}
		let thumbnails = !selected || if orbit {!rac_engine::ui::images::has(vp::profile_id(todo[0]))}else{!self.prepared.contains(&todo[0])};
		let mut job = Job { orbit, classes: todo, selected, thumbnails };
		if let Some(w) = &self.worker {
			match w.requests.try_send(job) {
				Ok(()) => return,
				Err(TrySendError::Full(unsent)) => {
					for id in unsent.classes { self.pending.remove(&id); }
					return;
				}
				Err(TrySendError::Disconnected(unsent)) => {
					self.fallback = true;
					self.pending.clear();
					self.worker = None;
					job = unsent;
				}
			}
		}
		// If Windows refused the worker, retain the previous synchronous path.
		let mut images = Vec::new();
		self.finish(process(iso, job), &mut images);
		crate::icons::put_models(images);
	}
}

thread_local! { static QUEUE: RefCell<Queue> = RefCell::new(Queue::default()); }

pub(super) fn prepare(classes: impl Iterator<Item = u16>) {
	QUEUE.with_borrow_mut(|q| {
		q.drain();
		q.submit(classes, false);
	});
}

pub(super) fn selected(class: u16) -> Option<Asset> {
	QUEUE.with_borrow_mut(|q| {
		q.drain();
		if !q.models.iter().any(|(id, _)| *id == class) {
			q.submit(std::iter::once(class), true);
		}
		let i = q.models.iter().position(|(id, _)| *id == class)?;
		q.models.remove(i).map(|(_, asset)| asset)
	})
}

