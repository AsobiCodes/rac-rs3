//! [PC] The card's half of lean bodies (pose_cache/lean.rs): the pose entries of such a slot are not written by the processor but bent
//! by one compute pass a body before anything of the picture reads them.
use super::super::gpuskin::PropInst;
use super::super::pose_cache::lean;
use super::super::presenter::GatedQueue;
use super::pose_reuse::PoseJob;
use rac_formats::mobies::MobyClass;
use std::sync::{Arc, Weak, atomic::Ordering};
use wgpu::{Buffer, BufferUsages as Use, util::DeviceExt};

/// Joints a body may have.
const JOINTS: usize = 256;

/// One lean slot of this picture and how far it reaches from its origin.
pub type Body = (usize, Arc<MobyClass>, Arc<Vec<[f32; 12]>>, f32);

struct Order { slot: usize, base: usize, class: Arc<MobyClass>, mats: Arc<Vec<[f32; 12]>>, due: bool }

#[derive(Default)]
pub(in crate::viewer) struct Lean {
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
		for (slot, class, mats, _) in self.given.drain(..) {
			let Some(i) = inst.get(slot) else { continue };
			let (base, n) = (i.k[2] as usize, i.k[3] as usize);
			let at = jobs.partition_point(|j| j.base < base);
			let Some(j) = jobs.get_mut(at).filter(|j| j.base == base && j.n == n && n == class.skin.len()) else { continue };
			if self.orders.iter().any(|o| o.base == base) { continue; }
			// What an earlier picture did not get to is still owed.
			let due = std::mem::take(&mut j.write) || old.iter().any(|o| o.due && o.slot == slot);
			self.orders.push(Order { slot, base, class, mats, due });
		}
	}

	/// Slot and reach of the bodies given for this picture.
	pub(super) fn reaches(&self) -> impl Iterator<Item = (usize, f32)> + '_ { self.given.iter().map(|b| (b.0, b.3)) }

	pub(super) fn is(&self, slot: usize) -> bool { self.orders.iter().any(|o| o.slot == slot) }

	/// `all`: the pose buffer is a new one.
	pub(in crate::viewer) fn renew(&mut self, all: bool) {
		if all { self.orders.iter_mut().for_each(|o| o.due = true); }
	}

	/// After the queue's writes, before the first reader of the picture.
	pub(in crate::viewer) fn record(&mut self, d: &wgpu::Device, q: &GatedQueue, enc: &mut wgpu::CommandEncoder, pose: &Buffer) {
		if !self.orders.iter().any(|o| o.due) { return; }
		let Some(Some(pipe)) = &self.pipe else { return };
		self.bodies.retain(|b| b.0.strong_count() > 0);
		let mut at = 0;
		let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("lean pose"), timestamp_writes: crate::viewer::passtime::cw("lean pose") });
		pass.set_pipeline(pipe);
		for o in self.orders.iter_mut().filter(|o| o.due) {
			o.due = false;
			if !self.bodies.iter().any(|b| b.0.as_ptr() == Arc::as_ptr(&o.class)) {
				let b = d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("lean body"), contents: bytemuck::cast_slice(&words(&o.class)), usage: Use::STORAGE });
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
			at += 1;
		}
	}
}

impl super::super::Gpu {
	/// Before the poses of a picture: the card's pipeline is there when lean bodies are wanted.
	pub fn lean_ready(&mut self) {
		if !lean::wanted() { return; }
		let l = &mut self.props_gpu.lean;
		if l.pipe.is_none() {
			l.pipe = Some(pipe(&self.device));
			lean::READY.store(matches!(l.pipe, Some(Some(_))), Ordering::Release);
		}
	}
	/// The lean bodies of this picture, before `set_props`.
	pub fn lean_bodies(&mut self, given: impl Iterator<Item = Body>) {
		self.props_gpu.lean.given.clear();
		self.props_gpu.lean.given.extend(given);
	}
}
