//! Immutable face handles and a reservation for the unused buffer suffix.
use super::{Charge, Layout, Stale};
use crate::viewer::gpu::plan64::why as trace;
use crate::viewer::{
    Scene, Vertex,
    gpu::{ClassFaces, plan64::HOST, props_append::model_vertices},
};
use rac_formats::mesh::Mesh;
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::size_of;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
};

pub(super) struct Template {
    pub verts: Vec<Vertex>,
    pub len: usize,
    pub rad: f32,
    pub faces: ClassFaces,
    _memory: Option<Charge>,
}

impl Template {
    pub(super) fn build(mesh: &Mesh) -> Result<Self, Stale> {
        let n = mesh.positions.len();
        if mesh.uvs.len() != n || mesh.faces.iter().any(|(_, f)| f.iter().any(|&i| i as usize >= n)) {
            return Err(trace::stale("snapshot_build"));
        }
        let memory = HOST
            .reserve(512 + n * size_of::<Vertex>())
            .ok_or_else(|| trace::stale("snapshot_build"))?;
        let _scratch = HOST
            .reserve(512 + n * 12 + mesh.faces.len() * 24)
            .ok_or_else(|| trace::stale("snapshot_host"))?;
        let (verts, rad) = model_vertices(mesh);
        Ok(Self {
            len: verts.len(),
            verts,
            rad,
            faces: ClassFaces::of(mesh),
            _memory: Some(memory),
        })
    }

    pub(super) fn same(&self, other: &Self) -> bool {
        self.faces == other.faces && self.rad.to_bits() == other.rad.to_bits() && self.len == other.len
    }
}

pub(super) type Models = HashMap<u32, Arc<Template>>;

fn models(scene: &Scene) -> Option<Models> {
    let mut models = Models::with_capacity(scene.props_class.len());
    for (i, &c) in scene.props_class.iter().enumerate() {
        if let std::collections::hash_map::Entry::Vacant(at) = models.entry(c) {
            at.insert(Arc::new(Template {
                len: scene.props_ranges[i].len(),
                verts: Vec::new(),
                rad: scene.props_rad[i],
                faces: scene
                    .class_faces
                    .get(&c)
                    .or_else(|| {
                        trace::unit(c);
                        trace::none("snapshot_faces")
                    })?
                    .clone(),
                _memory: None,
            }));
        }
    }
    Some(models)
}

pub(super) struct Tail {
    pub buffer: wgpu::Buffer,
    pub used: usize,
    pub chunks: usize,
    pub spare: Option<wgpu::Buffer>,
    writes: HashMap<wgpu::Texture, AtomicBool>,
    open: AtomicBool,
    pub submitted: AtomicBool,
}

impl Tail {
    pub(super) fn release(&self) {
        self.open.store(false, Ordering::Release);
    }
    fn busy(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }
    pub(super) fn repainted(&self, t: &wgpu::Texture) -> bool {
        self.writes.get(t).is_none_or(|v| v.load(Ordering::Acquire))
    }
}

#[derive(Default)]
struct Window {
    tail: Weak<Tail>,
    changed: bool,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

pub(super) fn busy() -> bool {
    WINDOW.with_borrow(|w| w.tail.upgrade().is_some_and(|t| t.busy()))
}

pub(super) fn capture(scene: &Scene, _base: &Layout) -> Option<(Models, Arc<Tail>)> {
    WINDOW.with_borrow_mut(|w| {
        if w.tail.upgrade().is_some_and(|t| t.busy()) {
            return trace::none("snapshot_capture");
        }
        w.changed = false;
        let models = models(scene)?;
        let writes = scene
            .live_tex
            .values()
            .map(|(_, v)| (v.texture().clone(), AtomicBool::new(false)))
            .collect();
        let guard = Arc::new(Tail {
            buffer: scene.props.vbuf.clone(),
            used: scene.props_model.len(),
            chunks: scene.props_model.count(),
            spare: scene.props_ibuf_spare.clone(),
            writes,
            open: AtomicBool::new(true),
            submitted: AtomicBool::new(false),
        });
        w.tail = Arc::downgrade(&guard);
        Some((models, guard))
    })
}

pub(super) fn with_window<T>(tail: &Arc<Tail>, work: impl FnOnce() -> T) -> Result<T, Stale> {
    WINDOW.with_borrow_mut(|w| {
        if w.changed || !tail.busy() || !w.tail.ptr_eq(&Arc::downgrade(tail)) {
            return Err(trace::stale("snapshot_with_window"));
        }
        Ok(work())
    })
}

// A same-size replacement can keep every handle and range.
pub(in crate::viewer::gpu) fn legacy_changed() {
    WINDOW.with_borrow_mut(|w| {
        if w.tail.strong_count() != 0 {
            w.changed = true;
        }
    });
}

pub(in crate::viewer::gpu) fn available(index: &wgpu::Buffer) -> bool {
    WINDOW.with_borrow(|w| {
        !w.tail
            .upgrade()
            .is_some_and(|t| t.busy() && t.submitted.load(Ordering::Acquire) && t.spare.as_ref() == Some(index))
    })
}

pub(in crate::viewer::gpu) fn legacy_capacity(scene: &Scene, capacity: usize) -> usize {
    WINDOW.with_borrow(|w| match w.tail.upgrade() {
        Some(t) if t.busy() && t.submitted.load(Ordering::Acquire) && t.buffer == scene.props.vbuf => {
            capacity.min(t.used)
        }
        _ => capacity,
    })
}

// A streaming rewrite can leave the bind group and the texture handle unchanged.
pub(in crate::viewer::gpu) fn note_write(tex: &wgpu::Texture) {
    WINDOW.with_borrow(|w| {
        if let Some(t) = w.tail.upgrade().filter(|t| t.busy()) {
            if let Some(flag) = t.writes.get(tex) {
                flag.store(true, Ordering::Release);
            }
        }
    })
}
