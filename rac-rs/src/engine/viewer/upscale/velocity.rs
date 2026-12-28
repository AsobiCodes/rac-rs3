//! [PC] Object motion of the upscaler inputs. The camera pass (motion.rs) is
//! exact for everything static. Moving objects overwrite its vectors in a separate pass, or in the camera pass itself
//! with motion_join at 1x. The same draws run in both paths: the props batch (`vs_props` posing: this frame's slot records and pose entries against a copy of last frame's, slot
//! index = identity; a slot that changed its kind or posed vertex count has no history) and the hero marker (world-space vertices
//! against a copy of last frame's). A fragment counts only where its depth matches the scene depth copy (the visible surface).
//! This frame's buffers are kept as next frame's history. Not covered (camera vectors / the reactive mask
//! instead): the CPU-clipped props, debris, effect quads, particles, water. Built only while RAC_UPSCALE_PREP is on.

use super::motion::{MotionGpu, MOTION_FORMAT};
use crate::viewer::Draw;
mod runs;
mod fetch;
mod join;

pub(super) const SHADER: &str = include_str!("velocity.wgsl");
/// `Vertex` (viewer.rs) stride; the position is its first field.
const VERTEX_STRIDE: u64 = 64;

/// The props batch: (model vertices, slot / vertex ids, indices, live draws, slot records, pose entries).
pub(in crate::viewer) type PropsIn<'a> = (&'a wgpu::Buffer, &'a wgpu::Buffer, &'a wgpu::Buffer, Vec<Draw>, &'a wgpu::Buffer, &'a wgpu::Buffer);
/// The hero marker: (world-space vertices, indices, draws).
pub(in crate::viewer) type HeroIn<'a> = (&'a wgpu::Buffer, &'a wgpu::Buffer, &'a [Draw]);

/// What the level pass drew this frame that moves on its own.
#[derive(Default)]
pub(in crate::viewer) struct Objects<'a> {
	pub props: Option<PropsIn<'a>>,
	pub hero: Option<HeroIn<'a>>,
    runs:runs::Runs,
    pose_end:u64,
    scene:Option<&'a crate::viewer::Scene>,
}

impl<'a> Objects<'a> {
	/// The props and the hero as the level pass draws them (pass_world.rs: shown, no warp).
	pub(in crate::viewer) fn of(scene: &'a crate::viewer::Scene, pg: &'a crate::viewer::gpuskin::PropsGpu) -> Objects<'a> {
		let shown = |on: bool| on && !scene.warp_shown;
		let props = scene.props_sj.as_ref().filter(|_| shown(scene.props_shown)).map(|sj| {
			let (insts, pose) = pg.storage();
			(&scene.props.vbuf, sj, &scene.props.ibuf, scene.props_live_draws(|_| true), insts, pose)
		});
		let hero = shown(scene.marker_shown).then(|| (&scene.marker.vbuf, &scene.marker.ibuf, &scene.marker.draws[..]));
		let mut objects=Objects {props,hero,runs:Default::default(),pose_end:pg.pose_end,scene:Some(scene)};
        if runs::enabled() {objects.plan(scene);}
        objects
	}
}

fn copyable(b: &wgpu::Buffer) -> bool {
	b.usage().contains(wgpu::BufferUsages::COPY_SRC)
}

/// A history buffer shaped like `src` (`usage` + COPY_DST).
fn history(device: &wgpu::Device, label: &str, src: &wgpu::Buffer, usage: wgpu::BufferUsages) -> wgpu::Buffer {
	device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: src.size(), usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

/// True only if this encoder initialized the entire history set from
/// the current inputs. A resized set starts with zero object motion.
fn ensure(device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, slot: &mut Vec<wgpu::Buffer>, cur: &[&wgpu::Buffer], usage: wgpu::BufferUsages) -> bool {
	let fresh = slot.len() != cur.len() || slot.iter().zip(cur).any(|(h, c)| h.size() != c.size());
	if fresh {
		*slot = cur.iter().map(|c| history(device, "upscale history", c, usage)).collect();
		for (h, c) in slot.iter().zip(cur) {
			enc.copy_buffer_to_buffer(c, 0, h, 0, c.size());
		}
	}
	fresh
}

struct Pipes {
	l_frame: wgpu::BindGroupLayout,
	props_pipe: wgpu::RenderPipeline,
	posed_pipe: Option<wgpu::RenderPipeline>,
	fetch_pipe: Option<wgpu::RenderPipeline>,
	hero_pipe: wgpu::RenderPipeline,
}

pub(in crate::viewer) struct VelocityGpu {
	l_props: wgpu::BindGroupLayout,
	separate: Pipes,
	joined: Option<Pipes>,
	report_join: bool,
    fetch: fetch::History,
    prev_records:usize,
    copy_end:u64,
	/// Last frame's slot records and pose entries.
	prev_props: Vec<wgpu::Buffer>,
	/// Last frame's hero vertices.
	prev_hero: Vec<wgpu::Buffer>,
}

impl Pipes {
	fn new(device: &wgpu::Device, l_props: &wgpu::BindGroupLayout, shared: Option<String>, fetch_on: bool) -> Self {
		let join = shared.is_some();
		let label = if join { "upscale objects joined" } else { "upscale objects" };
		let src = shared.map(std::borrow::Cow::Owned).unwrap_or(std::borrow::Cow::Borrowed(SHADER));
		let shader = crate::viewer::registry::shader(device, wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl(label, src)) });
		let uniform = wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
		let depth = wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None };
		let l_frame = if join { MotionGpu::frame_layout(device) } else {
			crate::viewer::registry::group(device, &wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &[uniform, depth] })
		};
		let targets = [
			Some(wgpu::ColorTargetState { format: MOTION_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL }),
			Some(wgpu::ColorTargetState { format: super::motion::DEPTH_FORMAT, blend: None, write_mask: wgpu::ColorWrites::empty() }),
		];
		let targets = &targets[..if join { 2 } else { 1 }];
		let pipe = |entry: &'static str, layouts: &[Option<&wgpu::BindGroupLayout>], buffers: &[Option<wgpu::VertexBufferLayout>]| {
			let pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some(entry), bind_group_layouts: layouts, immediate_size: 0 });
			crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
				label: Some(entry),
				layout: Some(&pl),
				vertex: wgpu::VertexState { module: &shader, entry_point: Some(entry), compilation_options: Default::default(), buffers },
				fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_object"), compilation_options: Default::default(), targets }),
				primitive: Default::default(),
				depth_stencil: None,
				multisample: Default::default(),
				multiview_mask: None,
				cache: None,
			})
		};
		let pos = |loc| wgpu::VertexBufferLayout { array_stride: VERTEX_STRIDE, step_mode: wgpu::VertexStepMode::Vertex, attributes: if loc == 0 { &wgpu::vertex_attr_array![0 => Float32x3] } else { &wgpu::vertex_attr_array![1 => Float32x3] } };
		let sj = wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![1 => Uint32x2] };
        let posed_pipe=runs::enabled().then(||{
            let mut once=pos(0);
            once.step_mode=wgpu::VertexStepMode::Instance;
            pipe("vs_props",&[Some(&l_frame),Some(l_props)],&[Some(once),Some(sj.clone())])
        });
		let props_pipe = pipe("vs_props", &[Some(&l_frame), Some(l_props)], &[Some(pos(0)), Some(sj)]);
		let hero_pipe = pipe("vs_hero", &[Some(&l_frame)], &[Some(pos(0)), Some(pos(1))]);
		let stream = || pipe("vs_pose_streams", &[Some(&l_frame), Some(l_props)], &fetch::layouts());
		let fetch_pipe = if !fetch_on { None } else if join {
			// The entire joined variant is guarded together.
			Some(stream())
		} else {
			crate::viewer::pipe_guard::optional(device, "motion fetch", stream)
		};
		Self { l_frame, props_pipe, posed_pipe, fetch_pipe, hero_pipe }
	}
}

impl VelocityGpu {
	pub(super) fn new(device: &wgpu::Device) -> VelocityGpu {
		let storage = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None };
		let l_props = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor { label: Some("upscale props"), entries: &[storage(0), storage(1), storage(2), storage(3)] });
		let separate = Pipes::new(device, &l_props, None, fetch::enabled(device));
		let mode = crate::devtune::f32("motion_join", 0.);
		let joined = join::build(device, &l_props, &separate, mode);
		VelocityGpu { l_props, separate, joined, report_join: mode >= 2., fetch:Default::default(), prev_records:0, copy_end:0, prev_props: Vec::new(), prev_hero: Vec::new() }
	}

	pub(super) fn can_join(&self) -> bool { self.joined.is_some() }

	/// With a camera group, initialize both histories before opening the
	/// common pass. Without one the camera was already drawn separately.
	pub(super) fn encode(&mut self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, mg: &MotionGpu, objs: &Objects, camera: Option<&wgpu::BindGroup>) {
		let pipes = if camera.is_some() { self.joined.as_ref().expect("joined pipeline") } else { &self.separate };
		let props = objs.props.as_ref().filter(|p| copyable(p.4) && copyable(p.5));
		let hero = objs.hero.filter(|h| copyable(h.0));
        let previous=self.prev_records;
        self.prev_records=props.map_or(0,|_|objs.runs.valid);
        let mut usage=wgpu::BufferUsages::STORAGE;
        if pipes.fetch_pipe.is_some() {
            usage |= wgpu::BufferUsages::VERTEX;
            self.fetch.prepare(objs.scene, props, &self.prev_props);
        }
		let props_fresh = match props {
			Some(p) => ensure(device, enc, &mut self.prev_props, &[p.4, p.5], usage),
			None => { self.prev_props.clear(); false }
		};
		let hero_fresh = match hero {
			Some(h) => ensure(device, enc, &mut self.prev_hero, &[h.0], wgpu::BufferUsages::VERTEX),
			None => { self.prev_hero.clear(); false }
		};
		if props.is_none() && hero.is_none() {
			if let Some(frame) = camera { drop(mg.camera(enc, frame)); }
			return;
		}
		let frame = camera.is_none().then(|| device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("upscale objects"),
			layout: &pipes.l_frame,
			entries: &[wgpu::BindGroupEntry { binding: 0, resource: mg.ubuf().as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(mg.depth_view()) }],
		}));
		let props_bind = props.map(|p| {
			let bufs = [p.4, p.5, &self.prev_props[0], &self.prev_props[1]];
			let entries: Vec<wgpu::BindGroupEntry> = bufs.iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() }).collect();
			device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("upscale props"), layout: &self.l_props, entries: &entries })
		});
		let mut pass = if let Some(group) = camera {
			if self.report_join && (props.is_some_and(|p| !p.3.is_empty()) || hero.is_some_and(|h| !h.2.is_empty())) {
				eprintln!("motion_join active: 1x camera and object motion in one pass");
				self.report_join = false;
			}
			mg.camera(enc, group)
		} else {
			let load = Some(wgpu::RenderPassColorAttachment { view: mg.motion_view(), resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } });
			enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("upscale objects"), color_attachments: &[load], depth_stencil_attachment: None, timestamp_writes: crate::viewer::passtime::rw("upscale objects"), occlusion_query_set: None, multiview_mask: None })
		};
		if let Some(group) = &frame { pass.set_bind_group(0, group, &[]); }
		if let (Some(p), Some(bind)) = (props, &props_bind) {
			pass.set_pipeline(&pipes.props_pipe);
			pass.set_bind_group(1, bind, &[]);
			pass.set_vertex_buffer(0, p.0.slice(..));
			pass.set_vertex_buffer(1, p.1.slice(..));
			pass.set_index_buffer(p.2.slice(..), wgpu::IndexFormat::Uint32);
            if let Some(stream) = &pipes.fetch_pipe && !self.fetch.cuts.is_empty() {
                self.fetch.draw(&mut pass, p, &self.prev_props, &pipes.props_pipe, stream);
            } else {
                let mut compact=false;
                for (i,d) in p.3.iter().enumerate() {
                    let posed=self.prev_records>0 && self.prev_records<=previous
                        && objs.runs.posed.get(i)==Some(&true) && pipes.posed_pipe.is_some();
                    if compact!=posed {
                        compact=posed;
                        pass.set_pipeline(if posed {pipes.posed_pipe.as_ref().unwrap()} else {&pipes.props_pipe});
                    }
                    pass.draw_indexed(d.start..d.start+d.count,0,0..1);
                }
            }
		}
		if let Some(h) = hero {
			pass.set_pipeline(&pipes.hero_pipe);
			pass.set_vertex_buffer(0, h.0.slice(..));
			pass.set_vertex_buffer(1, self.prev_hero[0].slice(..));
			pass.set_index_buffer(h.1.slice(..), wgpu::IndexFormat::Uint32);
			for d in h.2 {
				pass.draw_indexed(d.start..d.start + d.count, 0, 0..1);
			}
		}
		drop(pass);
        // The pass above only reads the current and previous buffers.
        // Their initialization copies are already the exact next history,
        // independently for the marker and the two props buffers.
        let once = (props_fresh || hero_fresh) && crate::devtune::f32("motion_copy", 0.) > 0.5;
        if let Some(p)=props {
            self.copy_end=self.copy_end.max(objs.pose_end);
            if !once || !props_fresh {
                // A skipped motion pass can hide earlier CPU and lean writes.
                // Only untouched capacity past both maxima is omitted.
                let size=if crate::devtune::f32("motion_span",0.)>0.5 {
                    p.5.size().min(self.copy_end)
                } else {p.5.size()};
                enc.copy_buffer_to_buffer(p.4,0,&self.prev_props[0],0,p.4.size());
                if size>0 { enc.copy_buffer_to_buffer(p.5,0,&self.prev_props[1],0,size); }
            }
        }
        if let Some(h)=hero && (!once || !hero_fresh) {
            enc.copy_buffer_to_buffer(h.0,0,&self.prev_hero[0],0,h.0.size());
        }
	}
}
