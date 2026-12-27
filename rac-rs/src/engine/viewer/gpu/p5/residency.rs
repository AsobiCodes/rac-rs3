//! The packet owns placements, not whole layers. Keep the original indices on
//! the CPU for other views. Only the GPU copy uses packed offsets.
use super::{Batch5, HashMap, Material, Range, SceneCtx, Texture, Vertex};
use crate::viewer::{presenter::GatedQueue, targets::mip_chain};
use std::sync::{Arc, LazyLock, Mutex};
use wgpu::{BindGroup, Buffer, BufferUsages, Device, util::DeviceExt};

#[derive(Clone, Copy)]
pub(super) struct Policy {
    mesh: bool,
    pages: bool,
}

impl Policy {
    pub(super) fn new(level: usize) -> Self {
        #[cfg(feature = "scene-winner")]
        let packet = crate::viewer::gpu_lost::new_look_only()
            && crate::viewer::studio::winner::selected(level)
            && crate::viewer::gpu::coverage::enabled();
        #[cfg(not(feature = "scene-winner"))]
        let packet = { let _ = level; false };
        Self {
            mesh: packet && crate::devtune::f32("vram_layers", 0.) > 0.5,
            pages: packet && crate::devtune::f32("vram_materials", 0.) > 0.5,
        }
    }
}

type Make = Box<dyn FnOnce() -> BindGroup + Send + Sync>;

#[derive(Clone)]
pub(super) enum Page {
    Ready(BindGroup),
    Deferred(Arc<LazyLock<BindGroup, Make>>),
}

impl Page {
    pub(super) fn bind(&self) -> &BindGroup {
        match self {
            Self::Ready(b) => b,
            Self::Deferred(b) => b,
        }
    }
}

pub(super) fn pages(
    materials: &mut [Material], ctx: &SceneCtx, textures: &HashMap<u32, Texture>,
    shared: &mut HashMap<u32, Page>, policy: Policy,
) -> Option<Vec<Page>> {
    materials.iter_mut().map(|m| {
        let local = m.pixels.is_some();
        let t = m.pixels.as_ref().or_else(|| textures.get(&m.page))?;
        if t.w * t.h != t.rgba.len() || t.w == 0 || t.h == 0 { return None; }
        // Embedded pixels can differ even when their page numbers match.
        if !local && let Some(page) = shared.get(&m.page) { return Some(page.clone()); }
        let page = if policy.pages {
            let pixels = if local { m.pixels.take()? } else {
                Texture { w: t.w, h: t.h, rgba: t.rgba.clone() }
            };
            let device = ctx.device.clone();
            let queue = ctx.queue.sync().clone();
            let layout = ctx.tex_layout.clone();
            let sampler = ctx.sampler.clone();
            let make: Make = Box::new(move || {
                let size = wgpu::Extent3d { width: pixels.w as u32, height: pixels.h as u32, depth_or_array_layers: 1 };
                SceneCtx::rgba(&device, &GatedQueue::immediate(queue), &layout, &sampler, &pixels,
                    size, mip_chain(&pixels), "of-level P5 colour").0
            });
            Page::Deferred(Arc::new(LazyLock::new(make)))
        } else {
            Page::Ready(ctx.upload(Some(t), &ctx.sampler))
        };
        if !local { shared.insert(m.page, page.clone()); }
        Some(page)
    }).collect()
}

// Each interval stores how many earlier indices were omitted. Subranges from
// cluster culling translate by the same amount as their parent material.
#[derive(Default)]
struct Offsets(Vec<(Range<u32>, u32)>);

impl Offsets {
    fn new(mut ranges: Vec<Range<u32>>) -> Self {
        ranges.sort_unstable_by_key(|r| r.start);
        let mut spans = Vec::<(Range<u32>,u32)>::new();
        let mut dropped = 0;
        let mut end = 0;
        for r in ranges.into_iter().filter(|r| !r.is_empty()) {
            if let Some((last,_)) = spans.last_mut() && r.start <= end {
                end = end.max(r.end);
                last.end = end;
            } else {
                dropped += r.start - end;
                end = r.end;
                spans.push((r,dropped));
            }
        }
        Self(spans)
    }

    fn translate(&self, r: &Range<u32>) -> Option<Range<u32>> {
        let i = self.0.partition_point(|(s,_)| s.end <= r.start);
        let (s,delta) = self.0.get(i)?;
        (s.start <= r.start && r.end <= s.end).then(|| r.start-*delta..r.end-*delta)
    }
}

pub(super) struct Buffers {
    pub(super) vertices: Buffer,
    pub(super) indices: Buffer,
    packed: Option<Offsets>,
}

impl Buffers {
    fn new(d: &Device, vertices: &[Vertex], indices: &[u32], packed: Option<Offsets>, late: bool) -> Self {
        let init = |label, usage, contents: &[u8]| d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label), contents, usage,
        });
        Self {
            vertices: init(if late {"of-level P5 vertices"} else {"P5 vertices"}, BufferUsages::VERTEX, bytemuck::cast_slice(vertices)),
            indices: init(if late {"of-level P5 indices"} else {"P5 indices"}, BufferUsages::INDEX, bytemuck::cast_slice(indices)),
            packed,
        }
    }

    pub(super) fn range(&self, r: &Range<u32>) -> Range<u32> {
        self.packed.as_ref().map_or_else(|| r.clone(), |p| p.translate(r).expect("checked range"))
    }
}

struct Source {
    device: Device,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

pub(super) struct Geometry {
    source: Option<Source>,
    gpu: Mutex<Option<Buffers>>,
}

impl Geometry {
    pub(super) fn new(ctx: &SceneCtx, vertices: Vec<Vertex>, indices: Vec<u32>, policy: Policy) -> Option<Self> {
        let limit = ctx.device.limits().max_buffer_size;
        if vertices.is_empty() || indices.is_empty() || std::mem::size_of_val(vertices.as_slice()) as u64 > limit
            || indices.len() as u64 * 4 > limit { return None; }
        if policy.mesh {
            let source = Source { device: ctx.device.clone(), vertices, indices };
            Some(Self { source: Some(source), gpu: Mutex::new(None) })
        } else {
            let gpu = Buffers::new(&ctx.device, &vertices, &indices, None, false);
            Some(Self { source: None, gpu: Mutex::new(Some(gpu)) })
        }
    }

    // Classic, receiver and indirect passes may ask for the original layout.
    // Once needed it serves all later draws, including the packet's far pass.
    pub(super) fn with<'a>(&self, original: bool, mut ranges: impl Iterator<Item=&'a Range<u32>>, draw: impl FnOnce(&Buffers)) {
        let mut gpu = self.gpu.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = &self.source && gpu.as_ref().is_none_or(|b| b.packed.as_ref()
            .is_some_and(|p| original || ranges.any(|r| p.translate(r).is_none()))) {
            *gpu = Some(Buffers::new(&s.device, &s.vertices, &s.indices, None, true));
        }
        draw(gpu.as_ref().expect("layer uploaded"));
    }

    #[cfg(feature = "scene-winner")]
    pub(super) fn submit(&self, r: &mut scene_winner::Distant, spans: Vec<(Range<u32>,u32)>) {
        self.with(false, spans.iter().map(|s| &s.0), |b| {
            let list: Vec<_> = spans.iter().map(|(range,slot)| (b.range(range), *slot)).collect();
            r.submit(&b.vertices, &b.indices, list);
        });
    }
}

#[cfg(feature = "scene-winner")]
impl super::LayerSet {
    pub(in crate::viewer) fn deferred(&self) -> bool {
        self.layers.iter().any(|b| b.deferred())
    }
}

#[cfg(feature = "scene-winner")]
impl Batch5 {
    fn deferred(&self) -> bool {
        self.geometry.source.is_some() || self.mats.iter().any(|m| matches!(m, Page::Deferred(_)))
    }

    pub(super) fn prepare_residual(&self, routes: &[&str]) {
        if !self.deferred() { return; }
        let mut needed = vec![false; self.parts.len()];
        let mut colour = needed.clone();
        let reason = |i: u32| routes.get(i as usize).copied().unwrap_or("unknown");
        for run in &self.runs {
            if (run.start..run.end).any(|i| !reason(i).is_empty()) {
                needed[run.mesh] = true;
                colour[run.mesh] = true;
            }
            if let Some((_,_,part,slot)) = run.tier {
                let why = reason(slot);
                needed[part] |= !why.is_empty();
                colour[part] |= !why.is_empty() && why != "native-far";
            }
        }
        let mut ranges = Vec::new();
        for (i,p) in self.parts.iter().enumerate().filter(|(i,_)| needed[*i]) {
            for (mat,ix) in p.spans.iter().chain(&p.light).chain(&p.far) {
                if colour[i] { self.mats[*mat].bind(); }
                ranges.push(ix.clone());
            }
            ranges.extend(p.sectors.iter().flatten().cloned());
        }
        let Some(s) = &self.geometry.source else { return };
        let mut gpu = self.geometry.gpu.lock().unwrap_or_else(|e| e.into_inner());
        if gpu.is_some() { return; }
        let offsets = Offsets::new(ranges);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        if !offsets.0.is_empty() {
            let mut remap = vec![u32::MAX; s.vertices.len()];
            for (range,_) in &offsets.0 {
                for &id in &s.indices[range.start as usize..range.end as usize] {
                    let mapped = &mut remap[id as usize];
                    if *mapped == u32::MAX {
                        *mapped = vertices.len() as u32;
                        vertices.push(s.vertices[id as usize]);
                    }
                    indices.push(*mapped);
                }
            }
            *gpu = Some(Buffers::new(&s.device, &vertices, &indices, Some(offsets), true));
        }
        let bytes = |v: usize, i: usize| v * std::mem::size_of::<Vertex>() + i * 4;
        eprintln!("memory: {} kept {} of {} KB of P5 geometry", self.inventory.asset,
            bytes(vertices.len(), indices.len()) / 1024, bytes(s.vertices.len(), s.indices.len()) / 1024);
    }
}

#[cfg(test)]
mod tests {
    use super::Offsets;

    #[test]
    fn clustered_and_shared_spans_keep_their_order() {
        let map = Offsets::new(vec![24..30, 6..12, 3..9, 6..12, 30..33, 12..12]);
        assert_eq!(map.translate(&(3..12)), Some(0..9));
        assert_eq!(map.translate(&(27..33)), Some(12..18));
        assert_eq!(map.translate(&(9..27)), None);
        assert_eq!(map.translate(&(12..15)), None);
        assert_eq!(map.translate(&(0..3)), None);
    }
}
