//! Optional Vulkan ray queries against the authored room and the actual posed meshes.
//! One immutable room BLAS. Moving batches can rebuild independently. The TLAS stays bound.
//! All positions are in the same Z-up world units as the raster pass.
use super::super::presenter::GatedQueue;
use std::path::Path;
use wgpu::{
	AccelerationStructureFlags as A, AccelerationStructureUpdateMode as Update, BlasTriangleGeometrySizeDescriptor as Geometry,
	BufferUsages as Use, ShaderStages as Stage, util::DeviceExt,
};

// Headroom for detailed accessories in the same BVH as the visible body.
const POS_LIMIT: usize = 572_000;
const TRI_LIMIT: usize = 726_000;
const MAX_ROOM: usize = 1_800_000;
const IDENTITY: [f32; 12] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.];

/// [P83 INSTALL] `RAC_NEED_RT=1` (an installed game): a card or driver without what the ray tracing needs gets a clear box, not a broken picture.
fn need(adapter: &wgpu::Adapter, supported: bool) {
	if supported || !std::env::var("RAC_NEED_RT").is_ok_and(|v| v == "1") {
		return;
	}
	let i = adapter.get_info();
	crate::install_data::tell(&format!("This version needs a graphics card with hardware ray tracing and an up-to-date driver with Vulkan.\n\nFound: {} ({:?}, driver {}).\n\nIf your card can do ray tracing, update its driver and make sure the renderer in the options is Vulkan.", i.name, i.backend, i.driver_info));
	std::process::exit(3);
}

/// [P87] Is the ray traced picture on in this run? For `--prepare`: without it the shaders it makes are not those of the game.
pub fn state() -> State {
	match STATE.load(std::sync::atomic::Ordering::Acquire) {
		1 => State::On,
		2 => State::Off,
		3 => State::NoData,
		_ => State::Unknown,
	}
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
	/// No look profile was found, or no device was asked for yet.
	Unknown,
	On,
	/// Switched off by the player, or the card cannot do it.
	Off,
	/// The card can, the files are not there.
	NoData,
}
static STATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub(in crate::viewer) fn device_request(adapter: &wgpu::Adapter, desc: &mut wgpu::DeviceDescriptor<'_>) {
	let Some(profile) = super::profile() else { return };
	let feature = wgpu::Features::EXPERIMENTAL_RAY_QUERY;
	let limits = adapter.limits();
	let supported = adapter.get_info().backend == wgpu::Backend::Vulkan
		&& adapter.features().contains(feature)
		&& limits.max_blas_primitive_count >= MAX_ROOM as u32
		&& limits.max_tlas_instance_count >= 2
		&& limits.max_blas_geometry_count >= 1
		&& limits.max_acceleration_structures_per_shader_stage >= 1;
	need(adapter, supported);
	let requested = !no_rays::off();
	// [P85 FIRST START] A list of our own in the look folder stands for maps that are still being downloaded.
	let ready = (profile.dir.join("shader_rooms.txt").is_file() || profile.presets.values().any(|p|crate::slim::is_file(p.dir.join("room.rt")))) && profile.dir.join("rays.wgsl").is_file();
	if adapter.get_info().backend == wgpu::Backend::Vulkan {
		for id in ["p30rt", "p30bounds", "p30optimized"] { crate::ui::live::set_dim(id, !supported || !ready); }
		crate::ui::live::set_dim("p30cast", !supported || !ready);
	}
	eprintln!("studio: Vulkan ray queries requested {requested}, adapter support {supported}, room data {ready}");
	STATE.store(if !supported {2} else if !ready {3} else if !requested {2} else {1}, std::sync::atomic::Ordering::Release);
	// Off keeps the device and the renderer built on it; only the rays end (`no_rays`).
	if !supported || !ready {
		return;
	}
	desc.required_features |= feature;
    #[cfg(feature="scene-winner")]
    super::winner::request(adapter,desc);
	super::deferred::request(&limits,&mut desc.required_limits);
	desc.required_limits = desc.required_limits.clone().using_acceleration_structure_values(limits);
	// SAFETY: optional private experiment on a supporting adapter. No unchecked handles or geometry.
	// Keep the normal wgpu validation enabled for every buffer, instance, layout and shader entry.
	desc.experimental_features = unsafe { wgpu::ExperimentalFeatures::enabled() };
}
pub(in crate::viewer) fn enabled(device: &wgpu::Device) -> bool {
	device.features().contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
}
pub(in crate::viewer) fn layout(device: &wgpu::Device, entries: &[wgpu::BindGroupLayoutEntry]) -> Vec<wgpu::BindGroupLayoutEntry> {
	let mut out = entries.to_vec();
    if super::tap28::enabled(){out.push(super::tap28::layout());}
	if enabled(device) {
		if meter::enabled() { out.push(meter::layout()); }
		if super::subcells::on() {out.push(super::subcells::layout());}
		if super::visibility::on(device) {out.push(super::visibility::layout());}
		if super::receiver::on(device) { out.push(super::receiver::layout()); }
		out.push(wgpu::BindGroupLayoutEntry {
			binding: 15,
			visibility: Stage::FRAGMENT,
			count: None,
			ty: wgpu::BindingType::AccelerationStructure { vertex_return: false },
		});
		out.push(wgpu::BindGroupLayoutEntry {
			binding: 16,
			visibility: Stage::FRAGMENT,
			count: None,
			ty: wgpu::BindingType::Buffer {
				ty: wgpu::BufferBindingType::Storage { read_only: true },
				has_dynamic_offset: false,
				min_binding_size: None,
			},
		});
	}
	out
}

fn size(n: usize, m: Option<usize>) -> Geometry {
	Geometry {
		vertex_format: wgpu::VertexFormat::Float32x3,
		vertex_count: n as u32,
		index_format: m.map(|_| wgpu::IndexFormat::Uint32),
		index_count: m.map(|f| 3 * f as u32),
		flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
	}
}
fn geometry(d: &wgpu::Device, dynamic: bool, capacity: Geometry) -> wgpu::Blas {
	let faces = capacity.index_count.unwrap_or(0) / 3;
	let policy = if dynamic { crate::devtune::f32("ray_policy", 0.) as u32 } else { 0 };
	let quick = match policy {
		1 => faces >= 32768,
		2 => faces >= 4096,
		_ => crate::devtune::f32("studio_trace_fast", if faces >= 32768 { 0. } else { 1. }) < 0.5,
	};
	d.create_blas(
		&wgpu::CreateBlasDescriptor {
			label: Some(if dynamic { "skinned geometry" } else { "scene geometry" }),
			update_mode: Update::Build,
			// Only substantial per-frame actor BLASes prefer build throughput.
            // Static rooms and small persistent objects retain trace priority.
            flags: if dynamic && quick { A::PREFER_FAST_BUILD } else { A::PREFER_FAST_TRACE },
		},
		wgpu::BlasGeometrySizeDescriptors::Triangles {
			descriptors: vec![capacity],
		},
	)
}
fn build<'a>(
	blas: &'a wgpu::Blas,
	size: &'a Geometry,
	verts: &'a wgpu::Buffer,
	indices: Option<&'a wgpu::Buffer>,
) -> wgpu::BlasBuildEntry<'a> {
	let span = wgpu::BlasTriangleGeometry {
		size,
		vertex_buffer: verts,
		first_vertex: 0,
		vertex_stride: 12,
		index_buffer: indices,
		first_index: indices.map(|_| 0),
		transform_buffer: None,
		transform_buffer_offset: None,
	};
	wgpu::BlasBuildEntry {
		blas,
		geometry: wgpu::BlasGeometries::TriangleGeometries(vec![span]),
	}
}
pub(super) fn read_room(device: &wgpu::Device, path: &Path) -> Option<(Vec<u8>, usize)> {
	// Keep the baseline device requirement. Refined rooms need both a
	// triangle input and one compact ray-hit record per triangle.
	let limits = device.limits();
	let max_room = 2_400_000usize.min(limits.max_blas_primitive_count as usize)
		.min((limits.max_buffer_size / 36) as usize)
		.min(limits.max_storage_buffer_binding_size as usize / 16);
	let len = crate::slim::size(path).ok()?;
	if len > 16 + 52 * max_room as u64 {
		return None;
	}
	let data = crate::slim::read(path).ok()?;
	if data.get(..8)? != b"TRACER02" {
		return None;
	}
	let n = u32::from_le_bytes(data.get(8..12)?.try_into().ok()?) as usize;
	if n == 0 || n > max_room || data.len() != 16 + n * 52 {
		return None;
	}
	if data[16..16 + n * 36]
		.chunks_exact(4)
		.any(|s| !matches!(f32::from_le_bytes(s.try_into().unwrap()),v if v.is_finite() && v.abs()<1e5))
	{
		return None;
	}
	Some((data, n))
}
mod reuse;
mod kept;
pub use kept::admission::{admit_rays, shell_reach};
use kept::{admission::{self, Refusal}, bodies::{Bodies, Body, Owner, Points}};
mod topology;
mod overlap;
mod coincident;
mod chunks;
mod far_rocks;
#[cfg(feature="scene-winner")]
mod moved;
pub(in crate::viewer) mod meter;
pub(in crate::viewer) mod no_rays;

#[cfg(feature="scene-winner")]
pub(in crate::viewer) mod shadow_map;

pub struct Trace {
    pub(in crate::viewer) roles:Vec<u8>,
	meter: Option<meter::Meter>,
	visibility: Option<wgpu::Buffer>,
    subcells:Option<wgpu::Buffer>,
	pub(in crate::viewer) receivers: Option<wgpu::Buffer>,
	previous: reuse::Previous,
	bodies: Bodies,
	counts: admission::Counts,
	admit: bool,
	/// What stands at the front of `pos` and `tri` (kept.rs).
	slots: Vec<kept::Slot>,
    topology: topology::Cache,
    skip_collapsed:bool, omitted:usize, compact_logged:bool,
	top: wgpu::Tlas,
    #[cfg(feature="scene-winner")]
    room_crc:u32,
    #[cfg(feature="scene-winner")]
    pub(super) scenery:Option<super::winner::Scenery>,
    #[cfg(feature="scene-winner")]
    pub(super) facade_only:bool,
    replay_room: Option<Vec<u8>>,
    #[cfg(feature="scene-winner")]
    moved: moved::Moved,
	_room: wgpu::Blas,
	hits: wgpu::Buffer,
	actors: Option<wgpu::Blas>,
	chunks: Option<chunks::Chunks>,
	vertex: wgpu::Buffer,
	index: wgpu::Buffer,
	pos: Vec<[f32; 3]>,
	tri: Vec<[u32; 3]>,
	visible: bool,
	printed: bool,
}

impl Trace {
    #[cfg(feature="scene-winner")]
    pub(super) fn shared(&self)->(&wgpu::Tlas,&wgpu::Buffer,u32){(&self.top,&self.hits,self.room_crc)}
	pub(in crate::viewer) fn new(device: &wgpu::Device, queue: &wgpu::Queue, art: Option<&super::Preset>, contents:&[u8]) -> Option<Self> {
		if !enabled(device) {
			return None;
		}
		let (mut bytes, mut n) = art.and_then(|s|super::early::room(&s.dir).unwrap_or_else(||read_room(device, &s.dir.join("room.rt")))).unwrap_or_else(|| {
			if art.is_some() {eprintln!("studio: no valid static ray geometry");}
			(vec![0u8; 68], 1)
		});
		#[cfg(feature="scene-winner")]
		let room_crc = if super::winner::requested(){crc32fast::hash(&bytes)}else{0}; // of the file, the packet is compared with it
		if let Some(a) = art { crate::viewer::own_shape::room(a.level, &mut bytes); far_rocks::cut(a.level, &mut bytes); n = ((bytes.len() - 16) / 52).max(1); }
		let (p, hit) = bytes[16..].split_at(n * 36);
		let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
			label: Some("static triangle soup"),
			contents: p,
			usage: Use::BLAS_INPUT,
		});
		let hits = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
			label: Some("ray hit attributes"),
			contents: hit,
			usage: Use::STORAGE,
		});
		let sz = size(n * 3, None);
		let room = geometry(device, false, sz.clone());
		let chunks = chunks::Chunks::new(device);
		let mut top = device.create_tlas(&wgpu::CreateTlasDescriptor {
			label: Some("studio scene"),
			max_instances: chunks.as_ref().map_or(2, |c| c.capacity() as u32 + 1),
			flags: A::PREFER_FAST_TRACE,
			update_mode: Update::Build,
		});
		top[0] = Some(wgpu::TlasInstance::new(&room, IDENTITY, 0, 1));
		let mut commands = device.create_command_encoder(&Default::default());
		let entry = build(&room, &sz, &input, None);
		commands.build_acceleration_structures([&entry], [&top]);
		queue.submit([commands.finish()]);
		let actors = chunks.is_none().then(|| geometry(device, true, size(POS_LIMIT, Some(TRI_LIMIT))));
		let tmp = |length| {
			device.create_buffer(&wgpu::BufferDescriptor {
				label: Some("live ray geometry"),
				size: length as u64,
				usage: Use::BLAS_INPUT | Use::COPY_DST | Use::STORAGE,
				mapped_at_creation: false,
			})
		};
		if art.is_some(){ eprintln!("studio: Vulkan RT active, {n} static triangles"); }
		Some(Self {
			roles:Vec::new(),
			top,
			_room: room,
            replay_room: super::tap28::replay_field().map(|_| bytes.clone()),
            #[cfg(feature="scene-winner")]
            moved: moved::Moved::of(art.map(|s|(s.level,s.dir.join("room.rt")))),
            #[cfg(feature="scene-winner")]
            scenery: super::winner::scenery(device,art,contents,p,hit),
            // These are the exact immutable attribute words uploaded above.
            // A moved room collapses triangles without changing primitive
            // indices. Other instances fail the static hit test.
            #[cfg(feature="scene-winner")]
            facade_only: crate::devtune::f32("facade_only",0.)>0.5 && hit.len()==16*n
                && hit.chunks_exact(16).all(|a| a[13] & 12 != 8),
            #[cfg(feature="scene-winner")]
            room_crc,
			receivers: super::receiver::buffer(device),
			visibility: super::visibility::buffer(device),
            subcells:super::subcells::buffer(device,contents,art.map(|a|a.family)),
			meter: meter::enabled().then(|| meter::Meter::new(device)),
			previous: Default::default(), slots: Vec::new(),
			bodies: Default::default(), counts: Default::default(), admit: false,
            topology: Default::default(),
            skip_collapsed:crate::devtune::f32("studio_pose_compact",0.)>0.5,
            omitted:0,compact_logged:false,
			hits,
			actors, chunks,
			vertex: tmp(POS_LIMIT * 12),
			index: tmp(TRI_LIMIT * 12),
			pos: Vec::new(),
			tri: Vec::new(),
			visible: false,
			printed: false,
		})
	}
	pub(in crate::viewer) fn bind<'a>(&'a self, out: &mut Vec<wgpu::BindGroupEntry<'a>>) {
		if let Some(m) = &self.meter { m.bind(out); }
        if let Some(b)=&self.subcells {out.push(wgpu::BindGroupEntry{binding:21,resource:b.as_entire_binding()});}
		if let Some(b)=&self.visibility {out.push(wgpu::BindGroupEntry{binding:20,resource:b.as_entire_binding()});}
		if let Some(b) = &self.receivers { out.push(wgpu::BindGroupEntry { binding: 19, resource: b.as_entire_binding() }); }
		out.push(wgpu::BindGroupEntry {
			binding: 15,
			resource: self.top.as_binding(),
		});
		out.push(wgpu::BindGroupEntry {
			binding: 16,
			resource: self.hits.as_entire_binding(),
		});
	}
    /// Optional pack-supplied diagnostic category. Never infer identity from
    /// proximity to the camera or from the number of submitted triangles.
    pub fn classify_slot(&mut self,slot:usize,role:u8) {
        if self.roles.len()<=slot {self.roles.resize(slot+1,0);}
        self.roles[slot]=role.min(2);
    }
    pub fn profile_roles(&self)->bool {crate::devtune::f32("studio_roles",0.)>0.5}
	fn begin_clear(&mut self) {
        #[cfg(feature="scene-winner")]
        if let Some(c) = &mut self.chunks { c.begin_subsets(); }
		self.finish_bodies();
        self.omitted=0;
        self.roles.clear();
		self.previous.begin_bodies(&mut self.bodies);
		self.previous.begin(&mut self.pos, &mut self.tri, &mut self.slots);
		let on = crate::devtune::f32("ray_work", 1.) > 0.5;
		self.admit = on && crate::devtune::f32("ray_admit", 1.) > 0.5;
		self.bodies.begin(on && crate::devtune::f32("ray_keep", 1.) > 0.5);
		let stream = on && crate::devtune::f32("ray_stream", 0.) > 0.5;
		self.bodies.arrive = self.bodies.enabled() && crate::devtune::f32("ray_arrive", 0.) > 0.5;
		self.bodies.set_streaming(stream, stream && crate::devtune::f32("ray_pack", 0.) > 0.5);
		self.bodies.prep = stream && self.admit && crate::devtune::f32("ray_prep", 0.) > 0.5;
		self.counts.begin(on && crate::devtune::f32("ray_count", 1.) > 0.5);
	}
	fn after_scenery(&mut self) {
        if let Some(c)=&mut self.chunks {c.scenery_done();}
		let prefix = kept::prefix(&self.slots);
		self.bodies.advance(prefix);
		self.counts.scenery(prefix);
	}
	fn live(&self) -> (usize, usize) {
		self.bodies.lengths(&self.pos, &self.tri)
	}
	fn finish_bodies(&mut self) {
		self.bodies.finish(&mut self.pos, &mut self.tri);
	}
	#[cfg(not(feature="scene-winner"))]
	pub(in crate::viewer) fn clear_beside<R>(&mut self, work: impl FnOnce() -> R) -> (R, bool) {
		(work(), false)
	}
	pub fn clear(&mut self) {
		self.begin_clear();
		#[cfg(feature="scene-winner")]
		self.add_moved();
		#[cfg(not(feature="scene-winner"))]
		{
			if let Some(c) = &mut self.chunks { c.begin(); }
			if !self.bodies.enabled() {
				self.pos.clear();
				self.tri.clear();
			}
		}
		self.after_scenery();
	}
	/// All skinned and rigid actors use the exact same transforms as the draw. Skip malformed or distant batches.
	pub fn add(&mut self, pts: &[[f32; 3]], faces: &[(u32, [u32; 3])], origin: [f32; 3], axes: [[f32; 3]; 3], scale: f32) {
		self.append(Points { all: pts, samples: None }, faces, origin, axes, scale, None, false, Owner::Borrowed);
    }
    pub fn add_class(&mut self, pts:&[[f32;3]], class:&std::sync::Arc<rac_formats::mobies::MobyClass>, origin:[f32;3], axes:[[f32;3];3], scale:f32) {
        self.append(Points { all: pts, samples: None }, &class.mesh.faces, origin, axes, scale, Some(class), false, Owner::Class(std::sync::Arc::downgrade(class)));
	}

	/// A lean body's shell (pose_cache/lean.rs) instead of its every vertex.
	pub fn add_shell(&mut self, pts: &[[f32; 3]], form: &crate::viewer::pose_cache::lean::Form, origin: [f32; 3], axes: [[f32; 3]; 3], scale: f32) {
		if !admit_rays(self, pts.len(), &form.faces, origin, axes, scale) {
			self.reject_shell(pts.len(), form, origin, scale);
			return;
		}
		self.append(Points { all: pts, samples: None }, &form.faces, origin, axes, scale, None, true, Owner::Borrowed);
	}

	/// The shell and its faces come from the same immutable owner. The
	/// positions are always supplied independently by this frame.
	pub fn add_shell_owned(&mut self, pts: &[[f32; 3]], form: &std::sync::Arc<crate::viewer::pose_cache::lean::Form>, origin: [f32; 3], axes: [[f32; 3]; 3], scale: f32) {
		if !self.bodies.arrive { return self.add_shell(pts, form, origin, axes, scale); }
		self.append(Points { all: pts, samples: None }, &form.faces, origin, axes, scale, None, true,
			Owner::Shell(std::sync::Arc::downgrade(form)));
	}

	pub fn sampled_owned(&mut self, pts: &[[f32; 3]], form: &std::sync::Arc<crate::viewer::pose_cache::rays::Rays>, origin: [f32; 3], axes: [[f32; 3]; 3], scale: f32) {
		if !self.bodies.arrive { return self.sampled(pts, &form.at, &form.faces, origin, axes, scale); }
		self.append(Points { all: pts, samples: Some(&form.at) }, &form.faces, origin, axes, scale, None, false,
			Owner::Sampled(std::sync::Arc::downgrade(form), pts.len()));
	}

	pub(super) fn sampled_hull(&mut self, pts: &[[f32; 3]], hull: &std::sync::Arc<super::casting::Hull>, origin: [f32; 3], axes: [[f32; 3]; 3], scale: f32) {
		if !self.bodies.arrive { return self.sampled(pts, &hull.samples, &hull.faces, origin, axes, scale); }
		self.append(Points { all: pts, samples: Some(&hull.samples) }, &hull.faces, origin, axes, scale, None, false,
			Owner::Hull(std::sync::Arc::downgrade(hull), pts.len()));
	}

	/// Only `samples` of the corners `pts`, and faces over them.
	pub fn sampled(&mut self, pts: &[[f32; 3]], samples: &[usize], faces: &[(u32, [u32; 3])], origin: [f32; 3], axes: [[f32; 3]; 3], scale: f32) {
		self.append(Points { all: pts, samples: Some(samples) }, faces, origin, axes, scale, None, false, Owner::Borrowed);
	}

	#[allow(clippy::too_many_arguments)]
    fn append(&mut self, points: Points<'_>, faces: &[(u32, [u32; 3])], origin: [f32; 3], axes: [[f32; 3]; 3], scale: f32, class:Option<&std::sync::Arc<rac_formats::mobies::MobyClass>>, shell: bool, owner: Owner) {
		let count = points.len();
		self.previous.appending();
		self.counts.offer(shell.then_some(count));
		if let Err(why) = admission::check(self.live(), self.omitted, count, faces.len(), origin, scale) {
			self.counts.reject(why);
			return;
		}
		// The owned shell bypasses the separate prediction above. Check
		// axes and the existence of a usable triangle after the same budget.
		if self.admit && matches!(&owner, Owner::Shell(_)) && !admission::possible(count, faces, axes) {
			self.counts.reject(Refusal::Invalid);
			return;
		}
		let (samples_valid, faces_valid) = self.bodies.validated(self.previous.bodies().0, &owner, count);
		if self.admit && !samples_valid && points.samples.is_some_and(|s| s.iter().any(|&i| i >= points.all.len())) {
			self.counts.reject(Refusal::Invalid);
			return;
		}
		let rows = kept::turned(axes, scale);
		let local = self.chunks.as_ref().and_then(|c|c.placement(rows,origin));
		let body = Body { points, faces, owner, rows, origin, local: local.is_some() };
		let cacheable = self.bodies.enabled() && !(body.local && class.is_some() && self.skip_collapsed && faces.len() >= 16_384);
		if cacheable && self.bodies.reuse(&body, &mut self.pos, &mut self.tri, self.previous.bodies()) {
			let (p, t) = self.live();
			if let Some(c) = &mut self.chunks { c.end(p, t, local.unwrap_or(IDENTITY)); }
			self.counts.accept(shell, true);
			return;
		}
		self.finish_bodies();
		let start = self.pos.len();
		self.pos.reserve(count);
		self.tri.reserve(faces.len());
		if !self.bodies.place(&body, &mut self.pos) {
			self.counts.reject(Refusal::Invalid);
			return;
		}
        let first=self.tri.len();
        if let Some(class)=class.filter(|_|faces.len()>=1024) {
            self.topology.append(class,count,start as u32,&mut self.tri);
        } else if faces_valid {
            self.tri.extend(faces.iter().map(|&(_, f)| f.map(|i| start as u32 + i)));
        } else if !self.bodies.shell_faces(&body, start as u32, &mut self.tri) {
            self.tri.extend(faces.iter().filter_map(|&(_,f)|f.iter().all(|i|(*i as usize)<count).then(||f.map(|i|start as u32+i))));
        }
        if first==self.tri.len(){self.pos.truncate(start);self.counts.reject(Refusal::Invalid);return;}
        if local.is_some() && class.is_some(){self.compact_pose(first);}
		let end = (self.pos.len(), self.tri.len());
		if cacheable { self.bodies.remember(&body, end); } else { self.bodies.advance(end); }
		self.counts.accept(shell, false);
		if let Some(c) = &mut self.chunks { c.end(self.pos.len(), self.tri.len(), local.unwrap_or(IDENTITY)); }
	}
	pub(in crate::viewer) fn record(&mut self, queue: &GatedQueue, enc: &mut wgpu::CommandEncoder, active: bool, staged: Option<(u64,u64)>) {
		self.finish_bodies();
		self.counts.report(active, self.live(), self.omitted, &self.slots);
		if let Some(m) = &mut self.meter { m.frame(enc, active); }
		if !active || self.tri.is_empty() {
			if self.visible {
				if let Some(c) = &mut self.chunks { c.hide(&mut self.top); }
				else { self.top[1] = None; }
				enc.build_acceleration_structures(std::iter::empty(), [&self.top]);
				self.visible = false;
			}
			return;
		}
		if !self.printed {
			eprintln!(
				"studio: Vulkan RT dynamic geometry {} vertices {} triangles",
				self.pos.len(),
				self.tri.len()
			);
			self.printed = true;
		}
		if self.chunks.is_some() {
			self.record_chunks(queue, enc, staged);
			return;
		}
		let (positions, indices) = self.previous.changes(&self.pos, &self.tri);
		if positions { queue.write_buffer(&self.vertex, 0, bytemuck::cast_slice(&self.pos)); }
		if indices { queue.write_buffer(&self.index, 0, bytemuck::cast_slice(&self.tri)); }
		if self.visible && !positions && !indices { return; }
		let current = size(self.pos.len(), Some(self.tri.len()));
		let actors = self.actors.as_ref().unwrap();
		let entry = build(actors, &current, &self.vertex, Some(&self.index));
		self.top[1] = Some(wgpu::TlasInstance::new(actors, IDENTITY, 1, 2));
        let _build = crate::viewer::framecsv::events::event("as_record", "single+TLAS", 1);
		enc.build_acceleration_structures([&entry], [&self.top]);
		self.visible = true;
	}
}
impl super::super::Gpu {
	pub fn studio_dynamic(&mut self) -> Option<&mut Trace> {
		self.metalenv.studio.trace.as_mut()
	}
}

impl Trace {
    pub(in crate::viewer) fn capture_final(&self) {
        use super::tap28::save;
        if let Some(room) = &self.replay_room { save("room.rt", room); }
        let mut table = String::from("slot\tcustom_index\tmask\tfirst_index\tindex_count\tmatrix_f32_bits_row_major\n");
        let mut row = |slot:usize, first:usize, n:usize, matrix:[f32;12]| {
            use std::fmt::Write;
            let (id, mask) = if slot == 0 { (0,1) } else { (1,2) };
            write!(table, "{slot}\t{id}\t{mask}\t{first}\t{n}").unwrap();
            for x in matrix { write!(table,"\t{:08x}", x.to_bits()).unwrap(); }
            table.push('\n');
        };
        row(0,0,self.replay_room.as_ref().map_or(0,|r|(r.len()-16)/52*3),IDENTITY);
        if self.visible {
            if let Some(c) = &self.chunks {
                for (i,(start,n,m)) in c.replay_spans().into_iter().enumerate() { row(i+1,start*3,n*3,m); }
            } else { row(1,0,self.tri.len()*3,IDENTITY); }
        }
        save("tlas.tsv",table.as_bytes());
        save("tlas_vertices.f32",if self.visible {bytemuck::cast_slice(&self.pos)} else {&[]});
        save("tlas_indices.u32",if self.visible {bytemuck::cast_slice(&self.tri)} else {&[]});
    }
}
