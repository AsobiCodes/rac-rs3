//! [PC] The card's half of lean bodies (pose_cache/lean.rs): the pose entries of such a slot are not written by the processor but bent
//! by one compute pass a body before anything of the picture reads them.
use super::super::gpuskin::{self, PropInst};
use super::super::pose_cache::lean;
use super::super::presenter::GatedQueue;
use super::pose_reuse::PoseJob;
use rac_formats::mobies::MobyClass;
use std::sync::{Arc, Weak, atomic::Ordering};
use wgpu::{Buffer, BufferUsages as Use, util::DeviceExt};

/// Joints a body may have.
const JOINTS: usize = 256;
mod bundle;
mod tiles;
mod rig_order;

/// One lean slot of this picture and how far it reaches from its origin.
pub type Body = (usize, Arc<MobyClass>, Arc<Vec<[f32; 12]>>, f32);

struct Order { slot: usize, base: usize, class: Arc<MobyClass>, mats: Arc<Vec<[f32; 12]>>, due: bool }

fn selective_refill() -> bool {
	!gpuskin::full_pose_upload() && !gpuskin::check::on() && crate::devtune::f32("pose_refill", 1.) > 0.5
}

fn job_at(jobs: &[PoseJob], base: usize, n: usize) -> Option<usize> {
	let at = jobs.partition_point(|j| j.base < base);
	jobs.get(at).filter(|j| j.base == base && j.n == n).map(|_| at)
}

/// A missed draw can leave a shared pose due under a different slot, or back on the CPU.
fn retry(jobs: &mut [PoseJob], old: &[Order]) {
	for o in old.iter().filter(|o| o.due) {
		if let Some(at) = job_at(jobs, o.base, o.class.skin.len()) {
			jobs[at].write = true;
		}
	}
}

#[derive(Default)]
pub(in crate::viewer) struct Lean {
    bundle:bundle::Bundle,
    rig:rig_order::Rig,
	tiled: bool,
	pipe: Option<Option<wgpu::ComputePipeline>>,
	given: Vec<Body>,
	orders: Vec<Order>,
	bodies: Vec<(Weak<MobyClass>, Buffer)>,
	rows: Vec<Buffer>,
}

fn pipe(d: &wgpu::Device) -> Option<wgpu::ComputePipeline> {
	crate::viewer::pipe_guard::optional(d, "lean pose", || {
		let m = crate::viewer::registry::shader(d, wgpu::ShaderModuleDescriptor { label: Some("lean pose"), source: wgpu::ShaderSource::Wgsl(include_str!("pose_lean.wgsl").into()) });
		crate::viewer::registry::compute(d, &wgpu::ComputePipelineDescriptor { label: Some("lean pose"), layout: None, module: &m, entry_point: Some("bend"), compilation_options: Default::default(), cache: None })
	})
}

fn words(c: &MobyClass) -> Vec<u32> {
	let mut out = Vec::with_capacity(c.skin.len() * 10);
	for ((p, n), s) in c.mesh.positions.iter().zip(&c.normals).zip(&c.skin) {
		out.extend(p.iter().chain(n).chain(&s.weights).map(|v| v.to_bits()));
		out.push(u32::from_le_bytes([s.joints[0], s.joints[1], s.joints[2], 0]));
	}
	out
}

impl Lean {
	/// The slots' records are made: a lean body's entries are not written by the processor, they are bent in `record`.
	pub(super) fn claim(&mut self, jobs: &mut [PoseJob], inst: &[PropInst]) {
		let old = std::mem::take(&mut self.orders);
		if old.iter().any(|o| o.due) && selective_refill() {
			retry(jobs, &old);
		}
		// Keep the slot out of CPU clipping even if the pipeline is unavailable.
		let keep_writes = !self.given.is_empty() && !matches!(self.pipe, Some(Some(_))) && selective_refill();
		for (slot, class, mats, _) in self.given.drain(..) {
			let Some(i) = inst.get(slot) else { continue };
			let (base, n) = (i.k[2] as usize, i.k[3] as usize);
			if n != class.skin.len() { continue; }
			let Some(at) = job_at(jobs, base, n) else { continue };
			if self.orders.iter().any(|o| o.base == base) { continue; }
			// What an earlier picture did not get to is still owed.
			let due = jobs[at].write || old.iter().any(|o| o.due && o.slot == slot);
			if !keep_writes { jobs[at].write = false; }
			self.orders.push(Order { slot, base, class, mats, due });
		}
		self.rig.claim(&self.orders);
	}

	/// Slot and reach of the bodies given for this picture.
	pub(super) fn reaches(&self) -> impl Iterator<Item = (usize, f32)> + '_ { self.given.iter().map(|b| (b.0, b.3)) }

	pub(super) fn is(&self, slot: usize) -> bool { self.orders.iter().any(|o| o.slot == slot) }
	pub(super) fn has_base(&self, base: u32) -> bool { self.orders.iter().any(|o| o.base == base as usize) }

	/// A new buffer or a forced upload needs every lean pose again.
	pub(in crate::viewer) fn renew(&mut self, all: bool) {
		self.rig.renew(all);
		if all { self.orders.iter_mut().for_each(|o| o.due = true); }
	}

	/// The debug readback runs before compute, so it needs the original whole write.
	pub(in crate::viewer) fn refill(&self, jobs: &[PoseJob], mut write: impl FnMut(&[PoseJob])) {
		if self.orders.is_empty() || !matches!(self.pipe, Some(Some(_))) || !selective_refill() {
			write(jobs);
		} else {
			refill_runs(jobs, &self.orders, write);
		}
	}

	/// After the queue's writes, before the first reader of the picture.
	pub(in crate::viewer) fn record(&mut self, d: &wgpu::Device, q: &GatedQueue, enc: &mut wgpu::CommandEncoder, pose: &Buffer) {
		if !self.orders.iter().any(|o| o.due) { return; }
        if self.rig.encode(d,q,enc,pose,&mut self.orders) {return;}
        if self.bundle.encode(d,q,enc,pose,&mut self.orders) {return;}
		let Some(Some(pipe)) = &self.pipe else { return };
		self.bodies.retain(|b| b.0.strong_count() > 0);
		let mut at = 0;
		let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("lean pose"), timestamp_writes: crate::viewer::passtime::cw("lean pose") });
		pass.set_pipeline(pipe);
		for o in self.orders.iter_mut().filter(|o| o.due) {
			if !self.bodies.iter().any(|b| b.0.as_ptr() == Arc::as_ptr(&o.class)) {
				let data = if self.tiled { tiles::words(&o.class) } else { words(&o.class) };
				let b = d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("lean body"), contents: bytemuck::cast_slice(&data), usage: Use::STORAGE });
				self.bodies.push((Arc::downgrade(&o.class), b));
			}
			let body = &self.bodies.iter().find(|b| b.0.as_ptr() == Arc::as_ptr(&o.class)).unwrap().1;
			if self.rows.len() == at {
				self.rows.push(d.create_buffer(&wgpu::BufferDescriptor { label: Some("lean rows"), size: 16 + 48 * JOINTS as u64, usage: Use::STORAGE | Use::COPY_DST, mapped_at_creation: false }));
			}
			let n = o.class.skin.len();
			let joints = o.mats.len().min(JOINTS);
			let mut rows: Vec<f32> = Vec::with_capacity(4 + 12 * joints);
			rows.extend([f32::from_bits(o.base as u32), f32::from_bits(n as u32), f32::from_bits(joints as u32), o.class.scale / 1024.]);
			rows.extend(o.mats[..joints].iter().flatten());
			q.write_buffer(&self.rows[at], 0, bytemuck::cast_slice(&rows));
			let entries: Vec<_> = [body, &self.rows[at], pose].into_iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() }).collect();
			let g = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("lean pose"), layout: &pipe.get_bind_group_layout(0), entries: &entries });
			pass.set_bind_group(0, &g, &[]);
			pass.dispatch_workgroups((n as u32).div_ceil(64), 1, 1);
			o.due = false;
			at += 1;
		}
	}
}

/// On growth even clean jobs need a write. Never bridge a range left to compute.
fn refill_runs(jobs: &[PoseJob], orders: &[Order], mut write: impl FnMut(&[PoseJob])) {
	let replaced = |j: &PoseJob| orders.iter().any(|o| o.due && o.base == j.base && o.class.skin.len() == j.n);
	for run in jobs.split(replaced) {
		if !run.is_empty() { write(run); }
	}
}

impl super::super::Gpu {
	/// Before the poses of a picture: the card's pipeline is there when lean bodies are wanted.
	pub fn lean_ready(&mut self) {
		if !lean::wanted() { return; }
		let l = &mut self.props_gpu.lean;
		if l.pipe.is_none() {
			// A cached body and its shader must use the same layout for
			// the entire lifetime of this Lean. Bundling uses ordinary rows.
			let tiled = tiles::pipe(&self.device);
			l.tiled = tiled.is_some();
			l.pipe = Some(tiled.or_else(|| pipe(&self.device)));
			if matches!(l.pipe,Some(Some(_))) { l.rig.ready(&self.device); }
			if !l.tiled && matches!(l.pipe, Some(Some(_))) { l.bundle.ready(&self.device); }
			lean::READY.store(matches!(l.pipe, Some(Some(_))), Ordering::Release);
		}
	}
	/// The lean bodies of this picture, before `set_props`.
	pub fn lean_bodies(&mut self, given: impl Iterator<Item = Body>) {
		self.props_gpu.lean.given.clear();
		self.props_gpu.lean.given.extend(given);
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_formats::{mesh::Mesh, mobies::Skin};

	fn order(base: usize, n: usize) -> Order {
		let mut mesh = Mesh::new("test".into());
		mesh.positions.resize(n, [0.; 3]);
		let class = Arc::new(MobyClass {
			mesh, scale: 1., skin: vec![Skin::single(0); n], normals: vec![[0.; 3]; n],
			flat: vec![], bsphere: [0.; 4], colour_start: 0, joints: 1, second_last_start: 0,
			last_start: 0, glow: 0, collision: None, metal: vec![], kind: 0, shadow_prims: vec![],
		});
		Order { slot: 9, base, class, mats: Arc::new(vec![[0.; 12]]), due: false }
	}

	fn jobs() -> [PoseJob<'static>; 6] {
		[0, 2, 4, 6, 8, 10].map(|base| PoseJob {
			base, n: 2, ps: &[[0.; 3]; 2], ns: &[[1.; 3]; 2], write: base == 4,
		})
	}

	fn runs(jobs: &[PoseJob], orders: &[Order]) -> Vec<std::ops::Range<usize>> {
		let mut out = Vec::new();
		refill_runs(jobs, orders, |run| {
			let last = run.last().unwrap();
			out.push(run[0].base..last.base + last.n);
		});
		out
	}

	#[test]
	fn growth_refills_clean_jobs_and_splits_at_exact_claims() {
		let jobs = jobs();
		let mut lean = Lean::default();
		lean.orders = vec![order(10, 2), order(0, 2), order(6, 2), order(2, 1)];
		lean.renew(false);
		assert_eq!(runs(&jobs, &lean.orders), [0..12]);
		lean.renew(true);
		assert_eq!(runs(&jobs, &lean.orders), [2..6, 8..10]);
		assert!(lean.orders.iter().all(|o| o.due));
		// No pipeline means one whole CPU write.
		let mut writes = Vec::new();
		lean.refill(&jobs, |run| writes.push(run.len()));
		assert_eq!(writes, [jobs.len()]);
	}

	#[test]
	fn adjacent_claims_never_produce_empty_writes() {
		let jobs = jobs();
		let mut lean = Lean::default();
		lean.orders = jobs.iter().map(|j| order(j.base, j.n)).collect();
		lean.renew(true);
		assert!(runs(&jobs, &lean.orders).is_empty());
		assert!(runs(&[], &lean.orders).is_empty());
		assert_eq!(runs(&jobs, &lean.orders[1..5]), [0..2, 10..12]);
	}

	#[test]
	fn only_one_slot_claims_the_exact_shared_pose() {
		let mut jobs = jobs();
		let mut lean = Lean::default();
		let inst = [3, 4, 4, 4].map(|base| PropInst { k: [1, 0, base, 2], ..PropInst::hidden() });
		for (slot, n) in [(0, 2), (1, 1), (2, 2), (3, 2)] {
			let o = order(4, n);
			lean.given.push((slot, o.class, o.mats, 0.));
		}
		lean.claim(&mut jobs, &inst);
		assert_eq!(lean.orders.len(), 1);
		assert!(lean.is(2) && lean.orders[0].due);
		assert_eq!(lean.orders[0].base, 4);
	}

	#[test]
	fn missed_draw_retries_the_range_even_if_the_slot_changes() {
		let mut jobs = jobs();
		let mut old = [order(2, 2), order(6, 1), order(8, 2)];
		old[0].due = true;
		old[1].due = true;
		retry(&mut jobs, &old);
		assert_eq!(jobs.map(|j| j.write), [false, true, true, false, false, false]);
	}
}
