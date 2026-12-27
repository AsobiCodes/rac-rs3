//! One speculative model at a time. Only the worker reads files.
use super::MobyClass;
use crate::viewer::framecsv::{self, events};
use crate::viewer::studio::ahead;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

static SERIAL: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicBool = AtomicBool::new(false);

pub(in super::super) fn enabled() -> bool {
	cfg!(panic = "unwind") && !FAILED.load(Ordering::Acquire) && crate::devtune::f32("form_step", 0.) > 0.5
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in super::super) struct Epoch {
	generation: u64,
	serial: u64,
}

impl Epoch {
	pub(in super::super) fn now() -> Self {
		Self { generation: crate::serve::generation(), serial: SERIAL.load(Ordering::Acquire) }
	}
}

#[derive(Clone, Copy)]
pub(in super::super) struct Ticket {
	pub(in super::super) level: u64,
	pub(in super::super) field: u64,
	pub(in super::super) epoch: Epoch,
	queued: Instant,
}

impl Ticket {
	pub(in super::super) fn live(self) -> bool {
		!FAILED.load(Ordering::Acquire) && self.epoch == Epoch::now()
	}
}

pub(super) struct Batch {
	pub(super) ticket: Ticket,
	pub(super) models: std::vec::IntoIter<Arc<MobyClass>>,
}

impl Batch {
	pub(super) fn new(level: u64, field: u64, mut batch: Vec<Arc<MobyClass>>) -> Self {
		batch.truncate(4);
		let ticket = Ticket { level, field, epoch: Epoch::now(), queued: Instant::now() };
		Self { ticket, models: batch.into_iter() }
	}
}

pub(in super::super) fn field() -> u64 {
	framecsv::FIELD.load(Ordering::Relaxed)
}

pub(in super::super) fn label(source: u64, branch: &str) -> String {
	if !events::enabled() {
		return String::new();
	}
	format!("source={source} field={} redraw={} presents={} {branch}", field(), crate::viewer::frame_clock::stamp(), framecsv::presents())
}

pub(super) fn reject(source: u64, count: usize, why: &str) {
	if events::enabled() {
		drop(events::event("form_reject", &label(source, why), count));
	}
}

pub(in super::super) fn late(source: u64) {
	if events::enabled() {
		drop(events::event("form_late", &label(source, "render"), 1));
	}
}

pub(in super::super) fn hit(source: u64, ready: Instant, bytes: usize) {
	if events::enabled() {
		let desc = format!("{} lead_us={}", label(source, "regular"), ready.elapsed().as_micros());
		drop(events::event("form_take_hit", &desc, bytes));
	}
}

pub(super) fn cancel() {
	SERIAL.fetch_add(1, Ordering::AcqRel);
	let desc = label(field(), "regular");
	let _cancel = events::event("form_cancel", &desc, 1);
	// A busy shelf is already invalid by serial. Never wait for a reader.
	let old = ahead::store().try_lock().ok().map(|mut s| s.reset_step(Epoch::now()));
	if let Some(old) = old
		&& !old.forms.is_empty()
	{
		reject(field(), old.forms.len(), "cancelled");
	}
}

pub(super) fn disable(source: u64) {
	FAILED.store(true, Ordering::Release);
	reject(source, 1, "disabled");
	super::cancel_regular();
}

fn attempt<T>(work: impl FnOnce() -> T, fail: impl FnOnce()) -> Option<T> {
	match catch_unwind(AssertUnwindSafe(work)) {
		Ok(result) => Some(result),
		Err(_) => {
			fail();
			None
		}
	}
}

pub(super) fn run(t: Ticket, class: &MobyClass) {
	if !t.live() {
		reject(t.field, 1, "expired");
		return;
	}
	let desc = if events::enabled() { format!("{} wait_us={}", label(t.field, "regular"), t.queued.elapsed().as_micros()) } else { String::new() };
	let prepared = attempt(
		|| {
			let _parse = events::event("form_parse_bg", &desc, 1);
			ahead::read(t.level, class, true, Some(t))
		},
		|| disable(t.field),
	);
	let Some(result) = prepared else { return };
	let outcome = result.and_then(|p| {
		let bytes = p.bytes();
		let mut s = ahead::store().try_lock().map_err(|_| "busy shelf")?;
		s.publish(t, p)?;
		Ok(bytes)
	});
	match outcome {
		Ok(bytes) => drop(events::event("form_bytes", &desc, bytes)),
		Err("late") => late(t.field),
		Err(reason) => reject(t.field, 1, reason),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::viewer::studio::ahead::{
		Key, Prepared, ROOM, STEP_ROOM, Shelf,
		shot::{Mail, Work},
	};
	use crate::viewer::studio::{detail, visual_identity};
	use rac_formats::{mesh::Mesh, mobies::Skin};

	fn model() -> MobyClass {
		let mut mesh = Mesh::new("triangle".into());
		mesh.positions = vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
		mesh.uvs = vec![[0., 0.], [1., 0.], [0., 1.]];
		mesh.faces.push((17, [0, 1, 2]));
		MobyClass {
			mesh,
			scale: 1.,
			skin: vec![Skin::single(0); 3],
			normals: vec![[0., 0., 1.]; 3],
			flat: vec![],
			bsphere: [0.; 4],
			colour_start: 3,
			joints: 1,
			second_last_start: 3,
			last_start: 3,
			glow: 0,
			collision: None,
			metal: vec![],
			kind: 0,
			shadow_prims: vec![],
		}
	}

	fn batch(field: u64) -> Batch {
		Batch::new(0, field, vec![Arc::new(model()); 5])
	}

	#[test]
	fn latest_batch_and_film_priority_between_models() {
		let mut m = Mail::default();
		assert!(m.replace(batch(7)).is_none());
		assert_eq!(m.replace(batch(8)).unwrap().models.len(), 4);
		assert!(matches!(m.next(), Some(Work::Model(t, _)) if t.field == 8));
		assert!(m.film((1, vec![Arc::new(model()); 25]), true));
		assert!(m.film((2, vec![]), true));
		assert!(!m.film((3, vec![]), true));
		assert!(matches!(m.next(), Some(Work::Film((1, v))) if v.len() == 24));
		assert!(matches!(m.next(), Some(Work::Film((2, _)))));
		assert_eq!(m.replace(batch(9)).unwrap().models.len(), 3);
		for _ in 0..4 {
			assert!(matches!(m.next(), Some(Work::Model(t, _)) if t.field == 9));
		}
		assert!(m.next().is_none());
	}

	#[test]
	fn switching_orders_releases_the_legacy_receiver() {
		let mut m = Mail::default();
		assert!(m.film((1, vec![]), false));
		assert!(m.film((2, vec![]), false));
		assert!(!m.film((3, vec![]), false));
		let Some(Work::Legacy(from)) = m.next() else { panic!() };
		m.replace(batch(4));
		assert_eq!(from.try_recv().unwrap().0, 1);
		assert_eq!(from.try_recv().unwrap().0, 2);
		assert!(matches!(from.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected)));
		assert!(matches!(m.next(), Some(Work::Model(t, _)) if t.field == 4));
	}

	#[test]
	#[cfg(panic = "unwind")]
	fn panic_drops_private_result_and_leaves_films() {
		let mut m = Mail::default();
		m.replace(batch(1));
		assert!(m.film((2, vec![]), true));
		let mut disabled = false;
		let result = attempt::<Prepared>(
			|| panic!("parse"),
			|| {
				disabled = true;
				m.latest = None;
			},
		);
		assert!(disabled && result.is_none());
		assert!(matches!(m.next(), Some(Work::Film((2, _)))));
		assert!(m.next().is_none());
	}

	// A single triangle in the reader's file format.
	fn triangle(tag: &str, c: &MobyClass) -> Key {
		let path = std::env::temp_dir().join(format!("form_step_{}_{tag}.mesh", std::process::id()));
		let id = visual_identity(c);
		let mut data = b"DETAIL01".to_vec();
		data.extend(id.to_le_bytes());
		for n in [3u32, 1, 3, 3, 3, 0, 1] {
			data.extend(n.to_le_bytes());
		}
		for i in 0..3 {
			for x in c.mesh.positions[i].into_iter().chain(c.normals[i]).chain(c.mesh.uvs[i]) {
				data.extend(x.to_le_bytes());
			}
			data.extend([0u8; 4]);
			for x in c.skin[i].weights {
				data.extend(x.to_le_bytes());
			}
		}
		for n in [0u32, 0, 1, 2] {
			data.extend(n.to_le_bytes());
		}
		std::fs::write(&path, data).unwrap();
		(path, id, true)
	}

	fn sample(tag: &str) -> Prepared {
		let c = model();
		let key = triangle(tag, &c);
		let form = detail::Form::parse(&c, &key.0, key.1, true).unwrap();
		std::fs::remove_file(&key.0).unwrap();
		Prepared { key, form, hull: Some(vec![0; 40]) }
	}

	#[test]
	fn quickload_same_planet_invalidates_pending_and_ready_work() {
		let mut s = Shelf::default();
		let t = batch(1).ticket;
		let p = sample("reload");
		let key = p.key.clone();
		s.publish(t, p).unwrap();
		s.step.epoch.serial = t.epoch.serial.wrapping_sub(1);
		assert!(s.take_step(&key).is_none());
		let mut old = t;
		old.epoch = s.step.epoch;
		assert_eq!(s.publish(old, sample("old")), Err("expired"));
		old = t;
		old.epoch.generation = t.epoch.generation.wrapping_sub(1);
		assert_eq!(s.publish(old, sample("generation")), Err("expired"));
		old = t;
		old.level += 1;
		assert_eq!(s.publish(old, sample("level")), Err("expired"));
		s.reset_step(t.epoch);
		assert!(s.step.forms.is_empty() && s.step.files.is_empty() && s.step.bytes == 0);
	}

	#[test]
	fn weapon_replacement_parent_variant_and_figure_must_match() {
		let mut s = Shelf::default();
		let mut p = sample("weapon");
		p.key.0 = "by_parent/1/variants/0001/body.mesh".into();
		let key = p.key.clone();
		s.publish(batch(1).ticket, p).unwrap();
		let mut other = model();
		other.mesh.positions[0][0] = 2.;
		assert!(s.take_step(&(key.0.clone(), visual_identity(&other), true)).is_none());
		assert!(s.take_step(&("by_parent/2/variants/0001/body.mesh".into(), key.1, true)).is_none());
		assert!(s.take_step(&("by_parent/1/variants/0002/body.mesh".into(), key.1, true)).is_none());
		assert!(s.take_step(&(key.0.clone(), key.1, false)).is_none());
		assert!(s.take_step(&key).is_some());
		assert!(s.take_step(&key).is_none());
		assert_eq!(s.step.bytes, 40);
		assert!(s.step.files.contains_key(&key.0.with_extension("hull")));
	}

	#[test]
	fn late_publication_cannot_replace_render_or_film() {
		let mut s = Shelf::default();
		let t = batch(1).ticket;
		let p = sample("made");
		s.made.insert(p.key.clone(), 1);
		assert_eq!(s.publish(t, p), Err("late"));
		let p = sample("film");
		s.forms.insert(p.key.clone(), p.form.clone());
		assert_eq!(s.publish(t, p), Err("late"));
		assert_eq!(s.forms.len(), 1);
		assert!(s.step.forms.is_empty() && s.step.files.is_empty() && s.step.bytes == 0);
	}

	#[test]
	fn sync_build_discards_a_result_that_arrived_during_parse() {
		let mut s = Shelf::default();
		let p = sample("racing");
		let key = p.key.clone();
		let t = batch(1).ticket;
		assert!(s.take_step(&key).is_none());
		s.publish(t, p).unwrap();
		assert!(s.discard(&key).is_some());
		assert!(s.take_step(&key).is_none());
		assert!(s.step.files.is_empty());
		assert_eq!(s.step.bytes, 0);
	}

	#[test]
	fn both_limits_include_hull_at_publication() {
		let mut s = Shelf::default();
		let t = batch(1).ticket;
		let p = sample("room");
		let cost = p.bytes();
		s.bytes = ROOM - cost + 1;
		assert_eq!(s.publish(t, p), Err("limit"));
		s.step.bytes = STEP_ROOM - cost + 1;
		s.bytes = 0;
		assert_eq!(s.publish(t, sample("step")), Err("limit"));
		s.bytes = ROOM - STEP_ROOM;
		s.step.bytes -= 1;
		s.publish(t, sample("exact")).unwrap();
		assert_eq!(s.step.bytes, STEP_ROOM);
	}

	#[test]
	fn changing_gs_keys_matches_a_synchronous_read() {
		if !enabled() {
			return;
		}
		let mut c = model();
		let key = triangle("gs", &c);
		let form = detail::Form::parse(&c, &key.0, key.1, true).unwrap();
		c.mesh.faces[0].0 = 913;
		assert_eq!(key.1, visual_identity(&c));
		let mut t = batch(1).ticket;
		{
			let mut s = ahead::shelf();
			t.level = s.level;
			s.publish(t, Prepared { key: key.clone(), form, hull: None }).unwrap();
			assert!(ahead::access(true).is_none());
		}
		std::fs::remove_file(&key.0).unwrap();
		let (hit, kept) = detail::shape(&c, &key.0, key.1, 1152.).unwrap();
		assert!(!ahead::shelf().step.forms.contains_key(&key));
		assert_eq!(triangle("gs", &c), key);
		let (sync, layout) = detail::shape(&c, &key.0, key.1, 1152.).unwrap();
		std::fs::remove_file(&key.0).unwrap();
		let mut s = ahead::shelf();
		s.made.remove(&key);
		if let Some(f) = s.forms.remove(&key) {
			s.bytes -= f.bytes();
		}
		drop(s);
		assert_eq!(hit.mesh.faces[0].0, 913);
		assert_eq!(hit.mesh.faces, sync.mesh.faces);
		assert_eq!(hit.mesh.positions, sync.mesh.positions);
		assert_eq!(hit.mesh.uvs, sync.mesh.uvs);
		assert_eq!(hit.normals, sync.normals);
		assert_eq!(hit.skin, sync.skin);
		assert_eq!(kept, layout);
	}
}
