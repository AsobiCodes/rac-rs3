//! Keep host material and depth for the subset of fixtures with a verified
//! one-to-one placement. Ambiguous placements stay in the opaque packet.
use super::{LayerSet,planes};

impl LayerSet {
    pub(in crate::viewer) fn fixture_at(&self, bounds: [f32;6]) -> Option<(usize,u32)> {
        let mut found = None;
        for (layer, batch) in self.layers.iter().enumerate() {
            for (id, &(c,r)) in batch.boxes.iter().enumerate() {
                if (0..3).all(|j| (c[j]-bounds[j]).abs()<0.002 && (r[j]-bounds[j+3]).abs()<0.002) {
                    if found.is_some() {return None;}
                    found = Some((layer,id as u32));
                }
            }
        }
        found
    }

    pub(in crate::viewer::gpu) fn draw_recess(
        &self, pass: &mut wgpu::RenderPass<'_>, pipe: &wgpu::RenderPipeline,
        m: [[f32;4];4], eye: [f32;3], fixtures: &[(usize,u32)],
    ) {
        if fixtures.is_empty() {return;}
        let ps = planes(m);
        let level = crate::viewer::vegfx::want();
        pass.set_pipeline(pipe);
        for (i,batch) in self.layers.iter().enumerate() {
            if !fixtures.iter().any(|&(layer,_)| layer==i) {continue;}
            let mut list = Vec::new();
            for cmd in batch.visible(&ps,eye,level) {
                for &(layer,id) in fixtures {
                    if layer==i && cmd.instances.contains(&id) {
                        super::append(&mut list,cmd.material,&cmd.indices,id..id+1);
                    }
                }
            }
            batch.issue(pass,&list,None,false);
        }
    }
}
