//! Native placement. Only the unused vertex suffix may share a live buffer.
use super::{
    Layout, Source, Stale,
    record::Recorder,
    snapshot::{self, Models, Tail, Template},
};
use crate::viewer::gpu::plan64::why as trace;
use crate::viewer::{
    Batch as DrawBank, Draw, Scene, Vertex,
    clip::{ClipPoly, PropFace},
    gpu::{
        ClassFaces,
        props_append::{class_prop_faces, faces_at},
        props_layout::layout_with,
    },
    gpuskin::{PoseEntry, PropInst},
};
use rac_formats::{mesh::Mesh, mobies::SLOT_MASK};
use std::collections::{HashMap, HashSet};
use std::mem::{size_of, swap};
use std::ops::Range;
use std::sync::Arc;

const V: usize = size_of::<Vertex>();

pub(super) struct Base {
    pub tail: Arc<Tail>,
    classes: Vec<u32>,
    ranges: Vec<Range<usize>>,
    order: Vec<usize>,
    index: wgpu::Buffer,
    attr: wgpu::Buffer,
    models: Models,
}

impl Base {
    pub(super) fn capture(s: &Scene, base: &Layout) -> Option<Self> {
        let n = s.props_class.len();
        if s.props_rad.len() != n
            || s.props_order.len() != n
            || s.prop_faces.len() != n
            || s.props_ranges
                .iter()
                .any(|r| r.start > r.end || r.end > s.props_model.len())
        {
            return trace::none("native_capture");
        }
        let (models, tail) = snapshot::capture(s, base)?;
        let attr = s.props_sj.clone().or_else(|| trace::none("native_attributes"))?;
        if tail.used * V > tail.buffer.size() as usize || tail.used * 8 > attr.size() as usize {
            return trace::none("native_capture");
        }
        Some(Self {
            tail,
            classes: s.props_class.clone(),
            ranges: s.props_ranges.clone(),
            order: s.props_order.clone(),
            index: s.props.ibuf.clone(),
            attr,
            models,
        })
    }

    pub(super) fn valid(&self, s: &Scene) -> bool {
        self.tail.buffer == s.props.vbuf
            && self.index == s.props.ibuf
            && Some(&self.attr) == s.props_sj.as_ref()
            && self.tail.used == s.props_model.len()
            && self.tail.chunks == s.props_model.count()
            && self.tail.spare == s.props_ibuf_spare
            && self.classes == s.props_class
            && self.order == s.props_order
            && self.ranges == s.props_ranges
    }
}

fn prefix(old: &[u32], src: &Source) -> bool {
    if !src.valid(old.len()) || src.changes.is_empty() {
        return false;
    }
    let mut changes = src.changes.iter().peekable();
    for (i, c) in old.iter().enumerate() {
        if changes.peek().is_some_and(|s| s.index == i) {
            changes.next();
        } else if *c != src.classes[i] {
            return false;
        }
    }
    true
}

fn draw_order(previous: &[usize], n: usize) -> Result<Vec<usize>, Stale> {
    let mut seen = vec![false; previous.len()];
    for &i in previous {
        let s = seen.get_mut(i).ok_or_else(|| trace::stale("native_draw_order"))?;
        if *s {
            return Err(trace::stale("native_draw_order"));
        }
        *s = true;
    }
    if n < previous.len() {
        return Err(trace::stale("native_draw_order"));
    }
    Ok(previous.iter().copied().chain(previous.len()..n).collect())
}

fn templates(src: &Source, old: &Base, rec: &mut Recorder<'_>) -> Result<Models, Stale> {
    if !prefix(&old.classes, src) {
        return Err(trace::stale("native_templates"));
    }
    let mut next = Models::with_capacity(src.classes.len());
    let mut ids = HashMap::new();
    let empty = Mesh::new(String::new());
    let special = crate::pack::get();
    let (lo, hi) = special.mesh_fallback;
    for s in &src.changes {
        rec.check()?;
        if let Some((key, _)) = &s.body {
            trace::unit(key.unit);
        }
        let c = src.classes[s.index];
        if c == special.prompt_class
            || (lo..hi).contains(&c)
            || old
                .classes
                .get(s.index)
                .is_some_and(|&k| k == special.prompt_class || (lo..hi).contains(&k))
        {
            return Err(trace::stale("native_templates"));
        }
        let id = s.body.as_ref().map(|(_, b)| Arc::as_ptr(b));
        if id.is_none() && old.models.get(&c).is_some_and(|m| m.len != 0) {
            return Err(trace::stale("native_templates"));
        }
        if let Some(first) = ids.insert(c, id) {
            if first != id {
                return Err(trace::stale("native_templates"));
            }
            continue;
        }
        let mesh = s.body.as_ref().map_or(&empty, |(_, b)| &b.mesh);
        if id.is_some() && (mesh.positions.is_empty() || mesh.faces.is_empty()) {
            return Err(trace::stale("native_templates"));
        }
        // Face groups survive the temporary vertex template.
        rec.memory
            .host(512 + mesh.faces.len() * if mesh.strip_phase.is_empty() { 28 } else { 96 })?;
        next.insert(c, Arc::new(Template::build(mesh)?));
    }
    let mut checked = HashSet::new();
    for (i, &c) in src.classes.iter().enumerate() {
        if src.changes.binary_search_by_key(&i, |s| s.index).is_ok() {
            continue;
        }
        let prior = old
            .models
            .get(&c)
            .ok_or_else(|| trace::stale("native_templates"))?;
        if prior.len != old.ranges[i].len() {
            return Err(trace::stale("native_templates"));
        }
        if checked.insert(c) {
            if let Some(new) = next.get(&c) {
                if !prior.same(new) {
                    return Err(trace::stale("native_templates"));
                }
            } else {
                next.insert(c, prior.clone());
            }
        }
    }
    Ok(next)
}

struct Placement {
    ranges: Vec<Range<usize>>,
    changed: Vec<bool>,
    end: usize,
    share: bool,
    suffix: bool,
}

fn place(
    old: &[Range<usize>],
    used: usize,
    capacity: usize,
    lengths: &[usize],
    changed: Vec<bool>,
) -> Result<Placement, Stale> {
    let mut end = used;
    let mut ranges = Vec::with_capacity(lengths.len());
    for (i, &len) in lengths.iter().enumerate() {
        if !changed[i] {
            ranges.push(old.get(i).ok_or_else(|| trace::stale("native_place"))?.clone());
        } else if len == 0 {
            ranges.push(0..0);
        } else {
            let at = end;
            end = end.checked_add(len).ok_or_else(|| trace::stale("native_place"))?;
            ranges.push(at..end);
        }
    }
    let share = end <= capacity;
    if !share {
        end = 0;
        for (r, &n) in ranges.iter_mut().zip(lengths) {
            let start = end;
            end = end.checked_add(n).ok_or_else(|| trace::stale("native_place"))?;
            *r = start..end;
        }
    }
    if end > u32::MAX as usize {
        return Err(trace::stale("native_place"));
    }
    Ok(Placement {
        ranges,
        changed,
        end,
        share,
        suffix: share,
    })
}

fn locations(src: &Source, old: &Base, next: &Models) -> Result<Placement, Stale> {
    let cap = (old.tail.buffer.size() as usize / V).min(old.attr.size() as usize / 8);
    let mut changed = vec![false; src.classes.len()];
    for s in &src.changes {
        let c = src.classes[s.index];
        changed[s.index] = old.classes.get(s.index) != Some(&c) || !Arc::ptr_eq(&old.models[&c], &next[&c]);
    }
    let lengths: Vec<_> = src.classes.iter().map(|c| next[c].len).collect();
    let mut p = place(&old.ranges, old.tail.used, usize::MAX, &lengths, changed)?;
    p.share = p.end <= cap;
    Ok(p)
}

type Runs = Vec<Vec<(u32, u32, u32)>>;
struct Geometry {
    classes: Vec<u32>,
    ranges: Vec<Range<usize>>,
    rad: Vec<f32>,
    model: Vec<Vertex>,
    start: usize,
    cf: HashMap<u32, ClassFaces>,
    order: Vec<usize>,
    runs: Runs,
    faces: Vec<Vec<PropFace>>,
    draws: Vec<Draw>,
    indices: Vec<u32>,
}

fn build(
    classes: &[u32],
    models: &Models,
    p: &Placement,
    order: Vec<usize>,
    slots: &HashMap<u32, usize>,
) -> Result<Geometry, Stale> {
    let cf: HashMap<_, _> = models.iter().map(|(&c, m)| (c, m.faces.clone())).collect();
    if cf
        .values()
        .any(|f| f.groups.iter().any(|g| !slots.contains_key(&(g.0 & SLOT_MASK))))
    {
        return Err(trace::stale("native_build"));
    }
    let start = if p.suffix {
        p.ranges
            .iter()
            .zip(&p.changed)
            .filter(|(r, ch)| **ch && !r.is_empty())
            .map(|(r, _)| r.start)
            .min()
            .unwrap_or(p.end)
    } else {
        0
    };
    let mut model = vec![<Vertex as bytemuck::Zeroable>::zeroed(); p.end - start];
    let mut rad = Vec::with_capacity(classes.len());
    let mut faces = Vec::with_capacity(classes.len());
    let mut templates = HashMap::new();
    for (i, (&c, r)) in classes.iter().zip(&p.ranges).enumerate() {
        let m = &models[&c];
        rad.push(m.rad);
        if p.suffix && !p.changed[i] {
            faces.push(Vec::new());
            continue;
        }
        if r.len() != m.verts.len() {
            return Err(trace::stale("native_build"));
        }
        if !r.is_empty() {
            model[r.start - start..r.end - start].copy_from_slice(&m.verts);
        }
        let template = templates
            .entry(c)
            .or_insert_with(|| class_prop_faces(&cf[&c], slots));
        faces.push(faces_at(r.start as u32, template));
    }
    let (draws, runs, indices) = layout_with(&cf, slots, classes, &p.ranges, &order, false);
    Ok(Geometry {
        classes: classes.to_vec(),
        ranges: p.ranges.clone(),
        rad,
        model,
        start,
        cf,
        order,
        runs,
        faces,
        draws,
        indices,
    })
}

fn attributes(slot: usize, len: usize) -> Vec<[u32; 2]> {
    (0..len as u32).map(|j| [slot as u32, j]).collect()
}

fn banks(
    old: &Base,
    p: &Placement,
    g: &Geometry,
    rec: &mut Recorder<'_>,
) -> Result<(wgpu::Buffer, wgpu::Buffer, wgpu::Buffer), Stale> {
    use wgpu::BufferUsages as U;
    let (vertices, attr) = if p.share {
        (old.tail.buffer.clone(), old.attr.clone())
    } else {
        let cap = p.end + (p.end / 16).min(1 << 16);
        let retired = old.tail.buffer.size() as usize + old.attr.size() as usize;
        if retired > cap * (V + 8) {
            rec.memory.device(retired - cap * (V + 8))?;
        }
        let vertices = rec.buffer(cap * V, U::VERTEX)?;
        let attr = rec.buffer(cap * 8, U::VERTEX)?;
        for (i, r) in p
            .ranges
            .iter()
            .enumerate()
            .filter(|(i, r)| !p.changed[*i] && !r.is_empty())
        {
            let at = old.ranges[i].start;
            rec.relocate(&old.tail.buffer, at * V, &vertices, r.start * V, r.len() * V)?;
            rec.relocate(&old.attr, at * 8, &attr, r.start * 8, r.len() * 8)?;
        }
        (vertices, attr)
    };
    let bytes = (g.indices.len() + (g.indices.len() / 16).min(3 << 16)) * 4;
    let indices = match &old.tail.spare {
        Some(bank) if bank.size() >= g.indices.len() as u64 * 4 && bank != &old.index => bank.clone(),
        _ => rec.buffer(bytes, U::INDEX)?,
    };
    for (i, r) in p
        .ranges
        .iter()
        .enumerate()
        .filter(|(i, r)| p.changed[*i] && !r.is_empty())
    {
        rec.model(&vertices, r.start * V, r.start - g.start..r.end - g.start)?;
        let _scratch = crate::viewer::gpu::plan64::HOST
            .reserve(r.len() * 8)
            .ok_or_else(|| trace::stale("native_banks"))?;
        let sj = attributes(i, r.len());
        rec.patch(&attr, r.start * 8, bytemuck::cast_slice(&sj))?;
    }

    Ok((vertices, attr, indices))
}

#[derive(Default)]
struct History {
    inst: Vec<PropInst>,
    pose: Vec<PoseEntry>,
    drawn: Vec<bool>,
    vis: Vec<bool>,
    late: Vec<usize>,
    sun: Vec<f32>,
    masked: Vec<(u32, u32)>,
    queue: Vec<ClipPoly>,
    glass: Vec<(u32, u32, u32)>,
    clipped: Vec<Draw>,
}

pub(super) struct Native {
    pub base: Base,
    model: super::Model,
    keep: Vec<bool>,
    geometry: Geometry,
    bank: DrawBank,
    attr: Option<wgpu::Buffer>,
    history: History,
}

impl Native {
    pub(super) fn vertices(&self) -> &[Vertex] {
        &self.geometry.model
    }

    pub(super) fn cook(
        src: &Source,
        old: Base,
        slots: &mut super::materials::Materials,
        rec: &mut Recorder<'_>,
    ) -> Result<Self, Stale> {
        rec.memory
            .host(4096 + src.classes.len() * 768 + src.changes.len() * 256)?;
        let models = templates(src, &old, rec)?;
        let p = locations(src, &old, &models)?;
        let mut bytes = 4096 + p.end.saturating_sub(old.tail.used) * V;
        let mut temporary = 0usize;
        for (i, c) in src.classes.iter().enumerate() {
            let f = &models[c].faces;
            let indices = f.groups.iter().map(|g| g.1.len() * 4).sum::<usize>();
            temporary = temporary
                .checked_add(indices)
                .ok_or_else(|| trace::stale("native_cook"))?;
            bytes = bytes
                .checked_add(
                    if p.changed[i] {
                        f.clipped.len() * size_of::<PropFace>() * 2
                    } else {
                        0
                    } + f.groups.len() * 192,
                )
                .ok_or_else(|| trace::stale("native_cook"))?;
        }
        rec.memory.host(bytes)?;
        let _indices = crate::viewer::gpu::plan64::HOST
            .reserve(temporary.max(1))
            .ok_or_else(|| trace::stale("native_host"))?;
        let order = draw_order(&old.order, src.classes.len())?;
        slots.plan(src, rec)?;
        let mut geometry = build(&src.classes, &models, &p, order, &slots.slots)?;
        rec.check()?;
        let (vbuf, attr, ibuf) = banks(&old, &p, &geometry, rec)?;
        let bank = DrawBank {
            vbuf,
            ibuf,
            draws: std::mem::take(&mut geometry.draws),
        };
        rec.indices(&bank.ibuf, std::mem::take(&mut geometry.indices), _indices)?;
        Ok(Self {
            model: super::Model::suffix(old.tail.chunks),
            keep: p.changed.iter().map(|&v| !v).collect(),
            base: old,
            geometry,
            bank,
            attr: Some(attr),
            history: History {
                inst: Vec::with_capacity(src.classes.len()),
                drawn: Vec::with_capacity(src.classes.len()),
                vis: Vec::with_capacity(src.classes.len()),
                late: Vec::with_capacity(src.classes.len()),
                sun: Vec::with_capacity(src.classes.len()),
                ..History::default()
            },
        })
    }

    pub(super) fn install(&mut self, s: &mut Scene) {
        let g = &mut self.geometry;
        swap(&mut s.props, &mut self.bank);
        swap(&mut s.props_sj, &mut self.attr);
        swap(&mut s.props_class, &mut g.classes);
        if self.base.tail.spare.as_ref() == Some(&s.props.ibuf) {
            s.props_ibuf_spare = Some(self.bank.ibuf.clone());
        }
        self.model.attach(&mut s.props_model, &mut g.model);
        for (i, &keep) in self.keep.iter().enumerate() {
            if keep {
                swap(&mut s.prop_faces[i], &mut g.faces[i]);
            }
        }
        swap(&mut s.props_ranges, &mut g.ranges);
        swap(&mut s.props_rad, &mut g.rad);
        swap(&mut s.class_faces, &mut g.cf);
        swap(&mut s.props_order, &mut g.order);
        swap(&mut s.slot_runs, &mut g.runs);
        swap(&mut s.prop_faces, &mut g.faces);
        let h = &mut self.history;
        if !self.keep.iter().take(self.base.classes.len()).all(|&v| v) {
            swap(&mut s.props_inst, &mut h.inst);
            swap(&mut s.props_pose, &mut h.pose);
        }
        swap(&mut s.props_drawn, &mut h.drawn);
        swap(&mut s.props_vis, &mut h.vis);
        swap(&mut s.props_late, &mut h.late);
        swap(&mut s.sun_rad, &mut h.sun);
        swap(&mut s.clip_masked, &mut h.masked);
        swap(&mut s.clip_queue, &mut h.queue);
        swap(&mut s.clip_glass, &mut h.glass);
        swap(&mut s.clip_batch.draws, &mut h.clipped);
        // Keep the current view. set_props clips the clean bank with this frame's poses.
        s.props_shown = false;
        s.props_alpha = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::{
        clip,
        gpu::{
            plan64::{Epoch, Slot},
            scene_ctx::push_mesh_vertices,
        },
        shadowvol,
    };

    #[test]
    fn only_listed_slots_can_break_the_old_prefix() {
        let mut src = Source {
            base: Layout::new(Epoch::new(1, 2, 3)),
            classes: vec![7, 0, 9],
            changes: vec![Slot { index: 1, body: None }],
            textures: Default::default(),
            chains: HashMap::new(),
        };
        assert!(prefix(&[7, 8, 9], &src));
        assert!(!prefix(&[8, 7, 9], &src));
        assert!(!prefix(&[7, 8], &src));
        src.changes.push(Slot { index: 1, body: None });
        assert!(!prefix(&[7, 8, 9], &src));
        assert_eq!(draw_order(&[1, 0], 4).unwrap(), [1, 0, 2, 3]);
        assert!(draw_order(&[0, 0], 2).is_err());
    }

    #[test]
    fn append_replace_and_recast_never_overwrite_an_old_range() {
        let ranges = [3..7, 0..3, 7..10];
        let p = place(&ranges, 10, 16, &[4, 2, 0, 4], vec![false, true, true, true]).unwrap();
        assert!(p.share);
        assert_eq!(p.ranges, [3..7, 10..12, 0..0, 12..16]);
        assert_eq!(p.end, 16);
        let full = place(&ranges, 10, 15, &[4, 2, 0, 4], vec![false, true, true, true]).unwrap();
        assert!(!full.share);
        assert_eq!(full.ranges, [0..4, 4..6, 6..6, 6..10]);
        assert_eq!(full.end, 10);
        assert!(place(&[], 1, 1, &[usize::MAX], vec![true]).is_err());
    }

    #[test]
    fn large_resident_append_only_builds_the_new_vertices() {
        let mut m = Mesh::new(String::new());
        let points = 50_002usize;
        m.positions = vec![[1., 0., 0.]; points];
        m.uvs = vec![[0.25, 0.5]; points];
        m.faces = (0..50_000u32).map(|i| (1, [i, i + 1, i + 2])).collect();
        let models = HashMap::from([(4, Arc::new(Template::build(&m).unwrap()))]);
        let at = 1_098_000;
        let p = place(
            &[at - points..at],
            at,
            2_200_000,
            &[points, points],
            vec![false, true],
        )
        .unwrap();
        let g = build(&[4, 4], &models, &p, vec![0, 1], &HashMap::from([(1, 5)])).unwrap();
        assert_eq!((g.start, g.model.len()), (at, points));
        assert_eq!(g.indices.len(), 300_000);
        assert_eq!(g.indices[150_000], at as u32);
        assert_eq!(g.indices[0], (at - points) as u32);
    }

    #[test]
    fn compact_bank_matches_serial_vertices_indices_runs_and_clip_faces() {
        let mut m = Mesh::new(String::new());
        m.positions = vec![[1., 0., 0.], [0., 0.5, -1.], [0., -0.7, 1.], [0., 0., 0.]];
        m.uvs = vec![[0.25, 0.5]; 4];
        m.faces = vec![(2 | 1 << 24, [0, 1, 2]), (1, [0, 2, 3]), (2 | 1 << 24, [3, 1, 0])];
        m.strip_phase = vec![crate::mesh::NO_PHASE, 1, 0];
        let empty = Mesh::new(String::new());
        let meshes = [&m, &empty, &m];
        let models = HashMap::from([
            (4, Arc::new(Template::build(&m).unwrap())),
            (7, Arc::new(Template::build(&empty).unwrap())),
        ]);
        let slots = HashMap::from([(1, 5), (2, 6)]);
        let p = place(&[0..4], 4, 4, &[4, 0, 4], vec![false, true, true]).unwrap();
        let g = build(&[4, 7, 4], &models, &p, vec![0, 1, 2], &slots).unwrap();
        let (mut vertices, mut indices) = (Vec::new(), std::collections::BTreeMap::<u32, Vec<u32>>::new());
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (i, mesh) in meshes.iter().enumerate() {
            let at = vertices.len();
            push_mesh_vertices(mesh, i, None, &mut vertices, &mut lo, &mut hi);
            let r = vertices[at..]
                .iter()
                .map(|v| {
                    let [x, y, z] = v.pos;
                    (x * x + y * y + z * z).sqrt()
                })
                .fold(0., f32::max);
            assert_eq!(r.to_bits(), g.rad[i].to_bits());
            for &(k, f) in &mesh.faces {
                indices.entry(k).or_default().extend(f.map(|ix| ix + at as u32));
            }
        }
        assert_eq!(
            bytemuck::cast_slice::<Vertex, u8>(&g.model),
            bytemuck::cast_slice::<Vertex, u8>(&vertices)
        );
        assert_eq!(g.indices, indices.into_values().flatten().collect::<Vec<_>>());
        assert_eq!(g.runs, shadowvol::slot_runs(&meshes));
        let sj: Vec<_> = g
            .ranges
            .iter()
            .enumerate()
            .flat_map(|(i, r)| attributes(i, r.len()))
            .collect();
        assert_eq!(sj, crate::viewer::gpuskin::slot_attr(&g.ranges));
        let serial = clip::replay_faces(&meshes, &slots);
        for ((faces, original), runs) in g.faces.iter().zip(serial).zip(&g.runs) {
            assert_eq!(faces.len(), original.len());
            for (a, b) in faces.iter().zip(original) {
                let k = runs.partition_point(|r| r.1 + r.2 <= b.slot);
                assert_eq!(
                    (a.slot, a.run, a.idx, a.phase, a.tex, a.cull),
                    (b.slot - runs[k].1, k as u32, b.idx, b.phase, b.tex, b.cull)
                );
            }
        }
    }
}
