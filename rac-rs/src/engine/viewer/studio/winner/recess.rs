//! An opaque page cannot represent the host's recessed panel and its
//! directional bevels independently. Transfer the whole matching fixture.
mod rim;
use super::{Stage, backend};
use crate::viewer::Scene;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Recess {
    candidates: Vec<(u32, [f32; 6])>,
    pub(super) draws: Vec<(usize, u32)>,
    scene: Option<usize>,
}

impl Recess {
    pub(super) fn new(input: &backend::SceneInputs, role: Option<u32>) -> Self {
        let area = input.geometry.contains_key("area_lighting");
        if !area && role.is_none() {return Self::default();}
        let data = &input.geometry;
        let mut batches = HashSet::new();
        let indices = &data["indices"];
        let vertices = &data["vertices"];
        let word = |p: &[u8]| u32::from_le_bytes(p[..4].try_into().unwrap()) as usize;
        for (i, batch) in data["batches"].chunks_exact(16).enumerate() {
            let start = word(batch) * 4;
            let end = start + word(&batch[4..]) * 4;
            let Some(span) = indices.get(start..end) else { continue };
            if area && rim::passive_pair(input, span) {batches.insert(i);}
            let Some(slot) = role else {continue};
            if span.chunks_exact(4).any(|ix| {
                let offset = word(ix) * 32 + 12;
                vertices.get(offset..offset + 4) == Some(&(slot as f32).to_le_bytes()[..])
            }) {
                batches.insert(i);
            }
        }
        let mut result = Self::default();
        for (id, item) in data["instances"].chunks_exact(96).enumerate() {
            let value = |i: usize| f32::from_le_bytes(item[i*4..i*4+4].try_into().unwrap());
            if value(23) == 0. && batches.contains(&(value(15) as usize)) {
                let bounds = [value(12),value(13),value(14),value(16),value(17),value(18)];
                if area && !rim::thin_disc([bounds[3], bounds[4], bounds[5]]) {continue;}
                result.candidates.push((id as u32, bounds));
            }
        }
        result
    }

    pub(super) fn sync(&mut self, scene: &Scene, renderer: &backend::Renderer, q: &wgpu::Queue) {
        let Some(layers) = &scene.p5 else {return};
        let identity = std::ptr::from_ref(layers) as usize;
        if self.candidates.is_empty() || self.scene == Some(identity) {return;}
        self.scene = Some(identity);
        self.draws.clear();
        for &(id, bounds) in &self.candidates {
            let found = layers.fixture_at(bounds);
            if renderer.set_fixture_visible(q,id,found.is_none()) {
                self.draws.extend(found);
            }
        }
        eprintln!("winner: host recess fixtures {}/{}", self.draws.len(), self.candidates.len());
    }
}

impl Stage {
    pub(in crate::viewer) fn recess_draws(&self) -> &[(usize,u32)] {
        &self.recess.draws
    }
}
