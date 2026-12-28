//! Index updates for replace_props and retexture_props. The active bank
//! already holds all unchanged runs except where the clipper masked faces.
//! Recreate the whole affected slot in that case, so no masked zero survives.
use super::*;
use std::ops::Range;
use super::super::index_window;

type Run = (u32, u32, u32);
type Layout = (Vec<Draw>, Vec<Vec<Run>>, Vec<u32>, Patch);

#[derive(Default)]
pub(in crate::viewer::gpu) struct Patch {
    // All lengths and offsets count u32 indices.
    pub(in crate::viewer::gpu) total: u32,
    copies: Vec<(u32, u32, u32)>,
    window: bool,
    writes: Vec<(u32, Range<usize>)>,
}

impl Patch {
    fn copy(&mut self, src: u32, len: u32) {
        if let Some((a, b, n)) = self.copies.last_mut()
            && *a + *n == src && *b + *n == self.total
        {
            *n += len;
        } else {
            self.copies.push((src, self.total, len));
        }
    }

    fn write(&mut self, range: Range<usize>) {
        if let Some((dst, prior)) = self.writes.last_mut()
            && *dst + prior.len() as u32 == self.total
        {
            prior.end = range.end;
        } else {
            self.writes.push((self.total, range));
        }
    }

    // Only a move needs another bank. With stationary runs the writes
    // are disjoint from all retained input and no submit is necessary.
    fn moves(&self) -> bool {
        self.copies.iter().any(|&(a, b, _)| a != b)
    }

    pub(in crate::viewer::gpu) fn upload(
        &self, device: &wgpu::Device, queue: &GatedQueue, scene: &mut Scene, indices: &[u32],
    ) {
        if self.window {
            index_window::record(device, queue, &scene.props.ibuf, scene.props_ibuf_spare.as_ref().unwrap(), &self.copies);
        } else if self.moves() {
            let _span = crate::viewer::profile::span("ap_patch_copy");
            let spare = scene.props_ibuf_spare.as_mut().unwrap();
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("props replacement"),
            });
            for &(src, dst, len) in &self.copies {
                enc.copy_buffer_to_buffer(&scene.props.ibuf, src as u64 * 4,
                    spare, dst as u64 * 4, len as u64 * 4);
            }
            // Retain the order appends/masks, then copy, then fresh ranges
            // even if the whole list is drained at a later queue boundary.
            queue.move_indices(enc.finish());
            std::mem::swap(&mut scene.props.ibuf, spare);
        }
        for (dst, r) in &self.writes {
            queue.write_buffer(&scene.props.ibuf, *dst as u64 * 4,
                bytemuck::cast_slice(&indices[r.clone()]));
        }
    }
}

// One group per texture key, in props_order within a key. Walking keys in
// ascending order also visits every slot's groups in its original run order.
pub(in crate::viewer::gpu) fn layout(
    scene: &Scene, classes: &[u32], ranges: &[Range<usize>], changed: &[u32],
) -> Option<Layout> {
    let _span = crate::viewer::profile::span("ap_patch_plan");
    // A re-cast can hand a slot to another class without moving its range.
    // Read the destination class, and never copy any run of its old owner.
    if classes.len() != scene.props_class.len() || ranges.len() != classes.len()
        || scene.props_ranges.len() != classes.len() || scene.props_order.len() != classes.len() {
        return None;
    }
    let mut dirty: Vec<bool> = classes.iter().map(|c| changed.contains(c)).collect();
    for &(slot, _) in &scene.clip_masked {
        *dirty.get_mut(slot as usize)? = true;
    }
    let mut groups = BTreeMap::<u32, Vec<(usize, &[u32])>>::new();
    let mut runs = vec![Vec::<Run>::new(); classes.len()];
    let mut seen = vec![false; classes.len()];
    let mut fresh = 0usize;
    for &s in &scene.props_order {
        if std::mem::replace(seen.get_mut(s)?, true) { return None; }
        let faces = &scene.class_faces.get(&classes[s])?.groups;
        if !dirty[s] && (classes[s] != scene.props_class[s] || ranges[s] != scene.props_ranges[s] || scene.slot_runs.get(s)?.len() != faces.len()) {
            return None;
        }
        runs[s].reserve_exact(faces.len());
        for (key, f) in faces {
            if dirty[s] { fresh += f.len(); }
            groups.entry(*key).or_default().push((s, f));
        }
    }
    let mut draws = Vec::with_capacity(groups.len());
    let mut indices = Vec::with_capacity(fresh);
    let mut patch = Patch::default();
    let bank = &scene.props.ibuf;
    for (key, slots) in groups {
        let start = patch.total;
        let texture = *scene.tex_slots.get(&(key & crate::mobies::SLOT_MASK))?;
        let cull = ((key >> 24) & 3) as u8;
        for (s, faces) in slots {
            let len = u32::try_from(faces.len()).ok()?;
            if len == 0 { return None; }
            let end = patch.total.checked_add(len)?;
            if end as u64 * 4 > bank.size() { return None; }
            if dirty[s] {
                let base = ranges[s].start as u32;
                let at = indices.len();
                indices.extend(faces.iter().map(|&i| i + base));
                patch.write(at..indices.len());
            } else {
                let (d, src, n) = scene.slot_runs[s][runs[s].len()];
                let draw = scene.props.draws.get(d as usize)?;
                let limit = src.checked_add(n)?;
                if len != n || draw.texture != texture || draw.cull != cull ||
                    src < draw.start || limit > draw.start.checked_add(draw.count)? ||
                    limit as u64 * 4 > bank.size()
                {
                    return None;
                }
                patch.copy(src, n);
            }
            runs[s].push((draws.len() as u32, patch.total, len));
            patch.total = end;
        }
        draws.push(Draw { inst: 0, cull, texture, start, count: patch.total - start });
    }
    if patch.moves() && crate::devtune::f32("ap_stream", 0.) > 0.5
        && bank.usage().contains(wgpu::BufferUsages::COPY_DST)
        && plan64::body_install::available(bank)
    {
        // Small shifts cost less transfer space than a full bank swap.
        // Generate only moving clean runs. Masked slots are already dirty.
        let moved: usize = patch.copies.iter().filter(|(a, b, _)| a != b).map(|p| p.2 as usize).sum();
        if moved <= 64 * 1024 {
            let _span = crate::viewer::profile::span("ap_patch_tail");
            indices.reserve(moved);
            for (s, slot) in runs.iter().enumerate().filter(|(s, _)| !dirty[*s]) {
                let base = ranges[s].start as u32;
                for (g, &(_, dst, len)) in slot.iter().enumerate() {
                    if scene.slot_runs[s][g].1 == dst { continue; }
                    let at = indices.len();
                    let faces = &scene.class_faces[&classes[s]].groups[g].1;
                    indices.extend(faces.iter().map(|&i| i + base));
                    patch.writes.push((dst, at..at + len as usize));
                }
            }
            patch.copies.retain(|(a, b, _)| a == b);
        }
    }
    if patch.moves() {
        // Do not allocate an extra bank, change capacity, or touch a bank
        // that the asynchronous installer has already started to fill.
        let spare = scene.props_ibuf_spare.as_ref()?;
        if index_window::fits(bank, spare, &patch.copies, patch.total as usize) {
            patch.window = true;
        } else if bank == spare || spare.size() != bank.size() ||
            !bank.usage().contains(wgpu::BufferUsages::COPY_SRC) ||
            !spare.usage().contains(wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC) ||
            !plan64::body_install::available(spare)
        {
            return None;
        }
    }
    Some((draws, runs, indices, patch))
}
