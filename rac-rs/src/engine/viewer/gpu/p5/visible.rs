//! Visibility and batching for the static scene layers. Keep the order of all surviving
//! triangles (including coplanar surfaces), and use the exact same list for Z and colour.
use super::{Batch5, LayerSet, Range, norm};

mod indirect;
#[cfg(feature="scene-winner")]
mod recess;
#[cfg(feature="scene-winner")]
pub(super) mod residual;
#[cfg(feature="scene-winner")]
pub(in crate::viewer) mod stands;

struct Command {
    material: usize,
    indices: Range<u32>,
    instances: Range<u32>,
}

pub(super) type Planes = [[f32; 4]; 4];
pub(super) fn planes(m: [[f32; 4]; 4]) -> Planes {
    std::array::from_fn(|j| {
        let mut p: [f32; 4] = std::array::from_fn(|k| {
            m[k][3] + if j % 2 == 0 { m[k][j / 2] } else { -m[k][j / 2] }
        });
        let n = norm([p[0], p[1], p[2]]).max(1e-8);
        for a in &mut p { *a /= n; }
        p
    })
}

fn distance(p: &[f32; 4], [x, y, z]: [f32; 3]) -> f32 {
    x * p[0] + y * p[1] + z * p[2] + p[3]
}

// Only lateral clip planes. Leave a margin for the rounding of transformed bounds
// and the vertex shader's dot products. Do not introduce a far clip.
pub(super) fn outside(ps: &Planes, (c, r): ([f32; 3], [f32; 3])) -> bool {
    ps.iter().any(|p| {
        let extent = r[0] * p[0].abs() + r[1] * p[1].abs() + r[2] * p[2].abs();
        let slack = 0.02 + 0.00001 * (p[3].abs() + c[0].abs() + c[1].abs() + c[2].abs() + extent);
        distance(p, c) < -extent - slack
    })
}

fn append(out: &mut Vec<Command>, mat: usize, ix: &Range<u32>, instances: Range<u32>) {
    if let Some(prev) = out.last_mut() {
        if prev.material == mat && prev.indices == *ix && prev.instances.end == instances.start {
            prev.instances.end = instances.end;
            return;
        }
    }
    out.push(Command { material: mat, indices: ix.clone(), instances });
}

impl Batch5 {
    fn visible(&self, ps: &Planes, eye: [f32; 3], level: u8) -> Vec<Command> {
        self.visible_for(ps,eye,level,None)
    }

    // Reject packet-owned spans before sector selection, range construction or
    // material expansion. The diagnostic walk asks for all source spans.
    fn visible_for(&self,ps:&Planes,eye:[f32;3],level:u8,owners:Option<&[&str]>)->Vec<Command>{
        let mut out = Vec::with_capacity(if owners.is_some(){64}else{self.runs.len()});
        let mut ranges = Vec::new();
        for r in &self.runs {
            if level < r.low || level > r.high || ps.iter().any(|p| distance(p, r.center) < -r.radius) {
                continue;
            }
            let d = if r.tier.is_some() || r.distance.is_finite() {
                norm(std::array::from_fn(|j| r.center[j] - eye[j]))
            } else { 0. };
            if d > r.distance + r.radius { continue; }
            let mut spans = &self.parts[r.mesh].spans;
            let mut ids = r.start..r.end;
            let mut original_far=false;
            if let Some((near, far, part, slot)) = r.tier {
                if d - r.radius > far {
                    spans = &self.parts[part].spans;
                    ids = slot..slot + 1;
                    original_far=true;
                } else if d - r.radius > near && self.parts[r.mesh].far.is_empty() && self.parts[r.mesh].adaptive.is_none() && !self.parts[r.mesh].light.is_empty() {
                    spans = &self.parts[r.mesh].light;
                }
            }
            if owners.is_some_and(|o|o.get(ids.start as usize..ids.end as usize)
                .is_some_and(|group|group.iter().all(|route|route.is_empty()))){continue;}
            ranges.clear();
            let part = &self.parts[r.mesh];
            let mut current = None;
            let mut first = ids.start;
            for k in ids.clone() {
                let bounds = self.boxes[k as usize];
                let owned=owners.and_then(|o|o.get(k as usize)).is_some_and(|route|route.is_empty());
                let band = (!owned && !outside(ps, bounds)).then(|| if original_far { 0 } else if part.adaptive.is_some() { self.calibration.level(k as usize) } else { part.band(eye, bounds) });
                if band != current {
                    if let Some(old) = current { ranges.push((first..k, old)); }
                    first = k;
                    current = band;
                }
            }
            if let Some(last) = current { ranges.push((first..ids.end, last)); }
            for (j, (mat, ix)) in spans.iter().enumerate() {
                for (span, band) in &ranges {
                    if *band == 255 { continue; }
                    // Stream validation requires the same ordered material spans.
                    let ix = match *band { 2 => &part.far[j].1, 1 => &part.light[j].1, 0 => ix,
                        v => &part.sectors[(v-3) as usize][j] };
                    if ix.is_empty() { continue; }
                    if let Some(groups) = part.groups.as_ref().filter(|_| *band==0 && r.tier.is_none()) {
                        for i in span.clone() {
                            let (c,e)=self.boxes[i as usize];
                            if ps.iter().all(|p| distance(p,c)>p[0].abs()*e[0]+p[1].abs()*e[1]+p[2].abs()*e[2]+0.03) {
                                append(&mut out,*mat,ix,i..i+1);
                            } else {
                                groups.ranges(ps,self.transforms[i as usize],j,|range| append(&mut out,*mat,&range,i..i+1));
                            }
                        }
                    } else { append(&mut out, *mat, ix, span.clone()); }
                }
            }
        }
        out
    }

    fn issue(&self, pass: &mut wgpu::RenderPass<'_>, list: &[Command], indirect: Option<&indirect::Encoded>, gpu:bool) {
        let stream=self.driven.as_ref().filter(|_|gpu);
        if stream.is_none() && list.is_empty() { return; }
        self.geometry.with(stream.is_some() || indirect.is_some(), list.iter().map(|c| &c.indices), |mesh| {
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_vertex_buffer(1, self.instances.slice(..));
            pass.set_vertex_buffer(2, self.calibration.gpu.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            if let Some(stream)=stream {stream.issue(pass,&self.mats);return;}
            if let Some(draws)=indirect {
                draws.draw(pass,&self.mats);
                return;
            }
            let mut active = usize::MAX;
            for cmd in list {
                if active != cmd.material {
                    pass.set_bind_group(1, self.mats[cmd.material].bind(), &[]);
                    active = cmd.material;
                }
                pass.draw_indexed(mesh.range(&cmd.indices), 0, cmd.instances.clone());
            }
        });
    }
}

#[derive(Default)]
pub(super) struct Cache {
    last: Option<([[f32;4];4], [f32;3], u8)>,
    lists: Vec<Vec<Command>>,
    encoded: Vec<Option<indirect::Encoded>>,
    gpu:bool,
}

impl LayerSet {
    fn lists(&self, m: [[f32;4];4], eye: [f32;3]) -> std::sync::MutexGuard<'_, Cache> {
        let level = crate::viewer::vegfx::want();
        let key = (m, eye, level);
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let gpu=self.classified(key);
        if cache.gpu!=gpu || cache.last != Some(key) || crate::devtune::f32("scene_reuse", 1.) < 0.5 {
            let ps = planes(m);
            cache.gpu=gpu;
            cache.lists = self.layers.iter().map(|l| {
                if gpu && l.driven.is_some() {Vec::new()} else {l.visible(&ps, eye, level)}
            }).collect();
            cache.encoded.clear();
            cache.last = Some(key);
        }
        cache
    }

    pub(in crate::viewer::gpu) fn receivers(&self, pass: &mut wgpu::RenderPass<'_>, m: [[f32; 4]; 4], eye: [f32; 3]) {
        let cache = self.lists(m, eye);
        for (i,l) in self.layers.iter().enumerate() { l.issue(pass, &cache.lists[i], cache.encoded.get(i).and_then(Option::as_ref),cache.gpu); }
    }

    pub(in crate::viewer::gpu) fn draw(
        &self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline,
        depth: Option<&wgpu::RenderPipeline>, cards: Option<&super::CardPipes>, m: [[f32; 4]; 4], eye: [f32; 3],
    ) {
        let cache = self.lists(m, eye);
        let lists = &cache.lists;
        if let Some(z) = depth {
            pass.set_pipeline(z);
            for (i,l) in self.layers.iter().enumerate() { l.issue(pass, &lists[i], cache.encoded.get(i).and_then(Option::as_ref),cache.gpu); }
            if let Some(c)=cards { for l in &self.layers { l.cards.draw(pass,&c.depth); } }
            crate::viewer::passtime::lap(pass, "layers depth");
        }
        pass.set_pipeline(pipeline);
        for (i,l) in self.layers.iter().enumerate() { l.issue(pass, &lists[i], cache.encoded.get(i).and_then(Option::as_ref),cache.gpu); }
        if let Some(c)=cards { for l in &self.layers { l.cards.draw(pass,&c.colour); } }
        if crate::viewer::gpu::props_live::stats_enabled() {
            if cache.gpu {
                eprintln!("copystat scene layers GPU classified, CPU triangles unavailable");
                return;
            }
            let count=self.layers.iter().map(|l|l.cards.data.len() as u64).sum::<u64>();
            let triangles: u64 = lists.iter().flatten().map(|c| c.indices.len() as u64 / 3 * c.instances.len() as u64).sum::<u64>()+count*2;
            eprintln!("copystat scene layers draws {} tris {triangles} depth {}", lists.iter().map(Vec::len).sum::<usize>()+self.layers.iter().map(|l|l.cards.list.len()).sum::<usize>(), depth.is_some());
        }
    }
}
