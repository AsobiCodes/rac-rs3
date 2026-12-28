//! Partial lean updates. Preserve output bytes only while this encoder
//! continuously owns the same class and range in the same pose buffer.
//! No visibility, previous-camera or animation-time assumptions.
use super::{Arc, Buffer, GatedQueue, JOINTS, MobyClass, Order, Use, Weak, selective_refill, tiles};
use wgpu::util::DeviceExt;

mod mask;

struct Written {
    base: usize,
    class: Weak<MobyClass>,
    mats: Arc<Vec<[f32; 12]>>,
}

impl Written {
    fn matches(&self, o: &Order) -> bool {
        self.base == o.base && self.class.as_ptr() == Arc::as_ptr(&o.class)
    }
}

struct Body {
    class: Weak<MobyClass>,
    vertices: Buffer,
    deps: mask::Dependencies,
}

impl Body {
    fn new(d: &wgpu::Device, c: &Arc<MobyClass>) -> Self {
        let vertices = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rig vertices"), contents: bytemuck::cast_slice(&tiles::words(c)), usage: Use::STORAGE,
        });
        Self { class: Arc::downgrade(c), vertices, deps: mask::Dependencies::new(c) }
    }
}

struct Slot {
    class: Weak<MobyClass>,
    job: Buffer,
    binding: wgpu::BindGroup,
    count: u32,
}

impl Slot {
    fn new(d: &wgpu::Device, layout: &wgpu::BindGroupLayout, body: &Body, pose: &Buffer, size: usize) -> Self {
        let job = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rig palette"), size: size as u64,
            usage: Use::STORAGE | Use::COPY_DST, mapped_at_creation: false,
        });
        let buffers = [&body.vertices, &job, pose];
        let entries = std::array::from_fn::<_, 3, _>(|i| wgpu::BindGroupEntry {
            binding: i as u32, resource: buffers[i].as_entire_binding(),
        });
        let binding = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rig pose"), layout, entries: &entries,
        });
        Self { class: body.class.clone(), job, binding, count: 0 }
    }
}

#[derive(Default)]
pub(super) struct Rig {
    pipeline: Option<(wgpu::ComputePipeline, wgpu::BindGroupLayout)>,
    bodies: Vec<Body>,
    slots: Vec<Slot>,
    prior: Vec<Written>,
    target: Option<Buffer>,
    pending: bool,
    rows: Vec<[u32; 4]>,
}

fn job_size(n: usize) -> usize {
    (1 + 3 * JOINTS + n.div_ceil(256)) * 16
}

impl Rig {
    pub(super) fn ready(&mut self, d: &wgpu::Device) {
        if crate::devtune::f32("rig_order", 0.) <= 0.5 || !selective_refill() { return; }
        self.pipeline = crate::viewer::pipe_guard::optional(d, "rig pose", || {
            let m = crate::viewer::registry::shader(d, wgpu::ShaderModuleDescriptor {
                label: Some("rig pose"), source: wgpu::ShaderSource::Wgsl(include_str!("rig_order/bend.wgsl").into()),
            });
            crate::viewer::registry::compute(d, &wgpu::ComputePipelineDescriptor {
                label: Some("rig pose"), layout: None, module: &m, entry_point: Some("bend"),
                compilation_options: Default::default(), cache: None,
            })
        }).map(|p| {
            let layout = p.get_bind_group_layout(0);
            (p, layout)
        });
    }

    /// Called after every claim, even with no jobs. Keep only ranges that
    /// cannot have been returned to CPU staging. A skipped record breaks
    /// continuity. The normal retry logic still owns the due flags.
    pub(super) fn claim(&mut self, orders: &[Order]) {
        if self.pipeline.is_none() { return; }
        if self.pending || !selective_refill() || crate::splitview::two_passes() {
            self.prior.clear();
        } else {
            self.prior.retain(|p| orders.iter().any(|o| p.matches(o)));
        }
        self.pending = orders.iter().any(|o| o.due);
    }

    pub(super) fn renew(&mut self, all: bool) {
        if all { self.prior.clear(); }
    }

    pub(super) fn encode(&mut self, d: &wgpu::Device, q: &GatedQueue, enc: &mut wgpu::CommandEncoder,
        pose: &Buffer, orders: &mut [Order]) -> bool {
        let Some((pipe, layout)) = &self.pipeline else { return false };
        self.pending = false;
        if !selective_refill() || crate::splitview::two_passes() || !eligible(d, pose, orders) {
            self.prior.clear();
            return false;
        }
        if self.target.as_ref() != Some(pose) {
            self.prior.clear();
            self.slots.clear();
            self.target = Some(pose.clone());
        }
        self.bodies.retain(|b| b.class.strong_count() > 0);
        self.slots.retain(|s| s.class.strong_count() > 0);
        let mut next = 0;
        for o in orders.iter_mut().filter(|o| o.due) {
            let id = Arc::as_ptr(&o.class);
            let body = match self.bodies.iter().position(|b| b.class.as_ptr() == id) {
                Some(i) => &self.bodies[i],
                None => {
                    self.bodies.push(Body::new(d, &o.class));
                    self.bodies.last().unwrap()
                }
            };
            let n = o.class.skin.len();
            let joints = o.mats.len().min(JOINTS);
            let mats = &o.mats[..joints];
            let prior = self.prior.iter().position(|p| p.matches(o));
            let before = prior.map(|i| {
                let v = &self.prior[i].mats;
                &v[..v.len().min(JOINTS)]
            });
            let rows = &mut self.rows;
            rows.clear();
            rows.push([o.base as u32, n as u32, joints as u32, (o.class.scale / 1024.).to_bits()]);
            rows.extend_from_slice(bytemuck::cast_slice::<_, [u32; 4]>(mats));
            let count = body.deps.select(before, mats, rows);
            if count > 0 {
                if count < n.div_ceil(64) as u32 { rows[0][2] |= 1 << 31; }
                // One distinct job buffer per dispatch, even for instances
                // of a shared class. Reuse its binding across order changes.
                if let Some(i) = self.slots[next..].iter().position(|s| s.class.as_ptr() == id) {
                    self.slots.swap(next, next + i);
                } else {
                    self.slots.push(Slot::new(d, layout, body, pose, job_size(n)));
                    let last = self.slots.len() - 1;
                    self.slots.swap(next, last);
                }
                let s = &mut self.slots[next];
                q.write_buffer(&s.job, 0, bytemuck::cast_slice(rows));
                s.count = count;
                next += 1;
            }
            if let Some(i) = prior {
                self.prior[i].mats = o.mats.clone();
            } else {
                self.prior.push(Written {
                    base: o.base, class: Arc::downgrade(&o.class), mats: o.mats.clone(),
                });
            }
            o.due = false;
        }
        self.slots.truncate(orders.len());
        if next > 0 {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("lean pose"), timestamp_writes: crate::viewer::passtime::cw("lean pose"),
            });
            pass.set_pipeline(pipe);
            for s in &self.slots[..next] {
                pass.set_bind_group(0, &s.binding, &[]);
                pass.dispatch_workgroups(s.count, 1, 1);
            }
        }
        true
    }
}

fn eligible(d: &wgpu::Device, pose: &Buffer, orders: &[Order]) -> bool {
    let limits = d.limits();
    let budget = limits.max_buffer_size.min(limits.max_storage_buffer_binding_size as u64);
    for (i, o) in orders.iter().enumerate() {
        let n = o.class.skin.len();
        // Direct pose_runs may bridge a CPU gap up to POSE_GAP (64).
        // Keep only large lean bodies well beyond the bridge threshold.
        if n < 4096 || n != o.class.normals.len() || n != o.class.mesh.positions.len()
            || n.div_ceil(64) > limits.max_compute_workgroups_per_dimension as usize
            || n as u64 * 40 > budget || job_size(n) as u64 > budget
            || (o.base + n) as u64 * 24 > pose.size()
            || orders[..i].iter().any(|p| p.base < o.base + n && o.base < p.base + p.class.skin.len())
        { return false; }
    }
    true
}
