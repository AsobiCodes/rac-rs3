//! Private survey layers. Validate the entire layer before masking a single original face.
//! Static replacements live in their own instance buffers. No collision or simulation state.
use super::{Mesh, SceneCtx, Texture, Vertex, mobies, shrubs, ties};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::path::Path;
use wgpu::util::DeviceExt;

type Matrix = [f32; 12];
const ID: Matrix = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.];
type Mask = Vec<u8>;
type Face = (u32, [u32; 3]);
type Place = (usize, usize, usize);
struct Piece {
    at: Option<Place>,
    first: usize,
    count: usize,
    vertices: usize,
}
struct Cursor<'a>(&'a [u8]);
impl<'a> Cursor<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u(&mut self) -> Option<usize> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?) as usize)
    }
    fn f<const N: usize>(&mut self) -> Option<[f32; N]> {
        let bytes = self.bytes(4 * N)?;
        let a: [f32; N] = std::array::from_fn(|i| {
            f32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap())
        });
        a.iter().all(|v| v.is_finite()).then_some(a)
    }
}
fn catalog(p: &Path, chunk: usize) -> Option<(Vec<Piece>, usize)> {
    let s = std::fs::read_to_string(p).ok()?;
    let (mut pieces, mut faces, mut tie) = (Vec::new(), 0, 0);
    for l in s.lines() {
        let mut it = l.split_whitespace().map(|v| v.parse::<usize>().ok());
        let mut word = || it.next().flatten();
        if word()? != pieces.len() {
            return None;
        }
        let (k, id, cls, _start, vertices, first, count) = (
            word()?,
            word()?,
            word()?,
            word()?,
            word()?,
            word()?,
            word()?,
        );
        if first != faces || count > 10_000_000 {
            return None;
        }
        let at = match k {
            0 => (cls == chunk).then_some((0, id, 0)),
            1 => {
                tie += 1;
                Some((1, tie - 1, 0))
            }
            2 => Some((2, id, 0)),
            _ => return None,
        };
        pieces.push(Piece {
            at,
            first,
            count,
            vertices,
        });
        faces += count;
    }
    (faces <= 25_000_000).then_some((pieces, faces))
}
struct Material {
    // One-based material address. Zero is reserved for retained PAL geometry.
    surface_id: u32,
    page: u32,
    pixels: Option<Texture>,
    gain: [f32; 4],
    glow: bool,
    flags:usize,
}
impl Material {
    fn existing(page: u32) -> Self {
        Self {
            surface_id: 0,
            page,
            pixels: None,
            gain: [1.; 4],
            glow: false,flags:0,
        }
    }
}
#[derive(Clone, Copy)]
struct Bounds {
    lo: [f32; 3],
    hi: [f32; 3],
}
impl Bounds {
    fn empty() -> Self {
        Self {
            lo: [f32::INFINITY; 3],
            hi: [f32::NEG_INFINITY; 3],
        }
    }
    fn point(&mut self, p: [f32; 3]) {
        for j in 0..3 {
            self.lo[j] = self.lo[j].min(p[j]);
            self.hi[j] = self.hi[j].max(p[j]);
        }
    }
    fn center(&self) -> [f32; 3] {
        std::array::from_fn(|j| (self.lo[j] + self.hi[j]) * 0.5)
    }
    fn radius(&self) -> [f32; 3] {
        std::array::from_fn(|j| (self.hi[j] - self.lo[j]) * 0.5)
    }
    fn transform(&self, t: Matrix) -> ([f32; 3], [f32; 3]) {
        let (x, r) = (self.center(), self.radius());
        (
            std::array::from_fn(|j| {
                t[4 * j + 3] + (0..3).map(|k| x[k] * t[4 * j + k]).sum::<f32>()
            }),
            std::array::from_fn(|j| (0..3).map(|k| r[k] * t[4 * j + k].abs()).sum::<f32>()),
        )
    }
}
mod tiers;
#[cfg(feature="scene-winner")]
mod step_rule;
#[cfg(feature="scene-winner")]
mod steps;
#[cfg(feature="scene-winner")]
pub(in crate::viewer) use steps::share;
mod driven;
mod history;
mod bands;
mod sectors;
mod clusters;
mod cards;
pub mod own;
pub(in crate::viewer) use cards::Pipes as CardPipes;
struct Part {
    sectors: Vec<Vec<Range<u32>>>,
    groups: Option<clusters::Groups>,
    adaptive: Option<Box<bands::Band>>,
    far: Vec<(usize, Range<u32>)>,
    bands: Option<[f32; 2]>,
    bounds: Bounds,
    spans: Vec<(usize, Range<u32>)>,
    light: Vec<(usize, Range<u32>)>,
}
struct Run {
    mesh: usize,
    start: u32,
    end: u32,
    low: u8,
    high: u8,
    center: [f32; 3],
    radius: f32,
    distance: f32,
    tier: Option<(f32, f32, usize, u32)>,
}
#[derive(Default)]
struct Draft {
    mats: Vec<Material>,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    parts: Vec<Part>,
    runs: Vec<Run>,
    matrices: Vec<Matrix>,
    sources: Vec<Vec<usize>>,
    placement_ids: Vec<(usize,usize)>,
    asset:String,
    material_count:usize,
    /// Bodies left out for the disc's own (own.rs).
    own:Option<std::sync::Arc<own::Rule>>,done:own::Done,
    /// The disc's clear panes (own.rs `panes`): no body of ours for them.
    panes:std::sync::Arc<std::collections::HashSet<usize>>,
}
impl Draft {
    fn mesh(&mut self, raw: &[Vertex], faces: &mut [(usize, [u32; 3])]) -> Option<()> {
        self.mesh_tiers(raw, faces, &mut [], &mut [])
    }
    fn mesh_tiers(
        &mut self,
        raw: &[Vertex],
        faces: &mut [(usize, [u32; 3])],
        light: &mut [(usize, [u32; 3])],
        far: &mut [(usize, [u32; 3])],
    ) -> Option<()> {
        let mut mid = tiers::Stream::new(light);
        let mut distant = tiers::Stream::new(far);
        faces.sort_unstable_by_key(|x| x.0);
        let mut part = Part {
            bounds: Bounds::empty(),
            spans: Vec::new(),
            light: Vec::new(),
            far: Vec::new(),
            bands: None,
            adaptive: None,
            sectors: Vec::new(),
            groups: None,
        };
        let mut cache = vec![(usize::MAX, 0); raw.len()];
        for group in faces.chunk_by(|a, b| a.0 == b.0) {
            let id = group[0].0;
            let m = self.mats.get(id)?;
            let begin = self.indices.len() as u32;
            for &(_, ix) in group {
                for i in ix {
                    let i = i as usize;
                    let link = cache.get_mut(i)?;
                    if link.0 != id {
                        let mut v = raw[i];
                        part.bounds.point(v.pos);
                        for j in 0..4 {
                            v.colour[j] *= m.gain[j];
                        }
                        v.light[0] = if m.glow { 1. } else { 0. };
                        v.light[2] = m.surface_id as f32;
                        *link = (id, self.vertices.len() as u32);
                        self.vertices.push(v);
                    }
                    self.indices.push(link.1);
                }
            }
            part.spans.push((id, begin..self.indices.len() as u32));
            mid.material(id, &cache);
            distant.material(id, &cache);
        }
        mid.finish(self.parts.len(), "middle", &mut self.indices, &mut part.light)?;
        distant.finish(self.parts.len(), "far", &mut self.indices, &mut part.far)?;
        self.parts.push(part);
        Some(())
    }
    fn placements(&mut self, c: &mut Cursor<'_>, ni: usize, pieces: &[Piece], growth: bool, tiers: bool) -> Option<()> {
        let mut groups =
            BTreeMap::<(usize, u8, u8, bool, [i32; 3]), (Bounds, Vec<Matrix>, Vec<usize>,Vec<(usize,usize)>)>::new();
        let rule=self.own.clone();
        if let Some(rule)=&rule {rule.survey(self,Cursor(c.0),ni);}
        for placement in 0..ni {
            let (id, lo, hi, source, mut t) = (c.u()?, c.u()?, c.u()?, c.u()?, c.f::<12>()?);
            if lo > hi || hi > 2 {
                return None;
            }
            let extra = source == u32::MAX as usize;
            if !extra && pieces.get(source)?.at.is_none() {
                continue;
            }
            if !extra && self.panes.contains(&source) && (placement+1<ni || !groups.is_empty()) {continue;}
            let (mut x, mut r) = self.parts.get(id)?.bounds.transform(t);
            if let Some(rule)=&rule {
                if rule.drops((!extra).then_some(source),x,r) {
                    self.done.out.push(placement);
                    // A layer never becomes empty: one of them stays, without a size.
                    if placement+1<ni || !groups.is_empty() {continue;}
                    (t,x,r)=(own::NOWHERE,[0.;3],[0.;3]);
                } else {self.done.stay.push([std::array::from_fn(|j|x[j]-r[j]-0.1),std::array::from_fn(|j|x[j]+r[j]+0.1)]);}
            }
            let cell = x.map(|v| (v / if extra { 20. } else { 37. }).floor() as i32);
            let (b, g, refs, ids) = groups
                .entry((id, lo as u8, hi as u8, extra, cell))
                .or_insert_with(|| (Bounds::empty(), Vec::new(), Vec::new(),Vec::new()));
            ids.push((placement,source));
            if !extra && tiers {
                refs.push(source);
            }
            b.point(std::array::from_fn(|j| x[j] - r[j]));
            b.point(std::array::from_fn(|j| x[j] + r[j]));
            g.push(t);
        }
        for ((mesh, low, high, extra, _), (b, g, refs, ids)) in groups {
            self.placement_ids.extend(ids);
            self.sources.push(refs);
            let start = self.matrices.len() as u32;
            self.matrices.extend(g);
            let distance = if growth && extra {
                if low == 2 { 57. } else { 102. }
            } else {
                f32::INFINITY
            };
            self.runs.push(Run {
                mesh,
                start,
                end: self.matrices.len() as u32,
                low,
                high,
                center: b.center(),
                radius: norm(b.radius()),
                distance,
                tier: None,
            });
        }
        Some(())
    }
    fn parse(
        &mut self,
        map: usize,
        data: &[u8],
        pieces: &[Piece],
        mask: &Mask,
        growth: bool,
        layer: usize,
        streams: [Option<&[u8]>; 2],
        views: &sectors::Masks,
        clip: &mut clusters::Map,
    ) -> Option<Vec<(Range<usize>, u8)>> {
        let mut c = Cursor(data);
        if c.bytes(8)? != b"P5SCENE1" || c.u()? != map {
            return None;
        }
        let (nm, ng, ni, ns) = (c.u()?, c.u()?, c.u()?, c.u()?);
        if nm > 16384 || ng > 32768 || ni == 0 || ni > 1_000_000 || ns > mask.len() {
            return None;
        }
        let mut lod = streams.map(|s| s.map(Cursor));
        for q in lod.iter_mut().flatten() {
            if q.bytes(8)? != b"P5LODS01"
                || q.u()? != map
                || q.u()? != ng
                || q.u()? != data.len()
                || q.u()? != 0
            {
                return None;
            }
        }
        self.material_count=nm;
        for material in 0..nm {
            let (page, w, h, flags, gain) = (c.u()? as u32, c.u()?, c.u()?, c.u()?, c.f::<4>()?);
            if w > 4096 || h > 4096 || (w == 0) != (h == 0) || flags > 15 {
                return None;
            }
            let pixels = if w > 0 {
                Some(Texture {
                    w,
                    h,
                    rgba: bytemuck::cast_slice(c.bytes(4 * w * h)?).to_vec(),
                })
            } else if page == u32::MAX {
                Some(Texture {
                    w: 1,
                    h: 1,
                    rgba: vec![[255; 4]],
                })
            } else {
                None
            };
            self.mats.push(Material {
                surface_id: if material < 1024 && layer < 5 {
                    (layer * 1024 + material + 1) as u32
                } else {
                    0
                },
                page,
                pixels,
                gain,
                glow: flags & 4 != 0,flags,
            });
        }
        for mesh in 0..ng {
            let (nv, nf) = (c.u()?, c.u()?);
            if nf == 0
                || nv == 0
                || nv > 4_000_000
                || nf > 6_000_000
                || nv * 48 + nf * 16 > c.0.len()
            {
                return None;
            }
            let mut vs = Vec::with_capacity(nv);
            for _ in 0..nv {
                vs.push(Vertex {
                    pos: c.f()?,
                    normal: c.f()?,
                    uv: c.f()?,
                    colour: c.f()?,
                    light: [0.; 4],
                });
            }
            let mut faces = Vec::with_capacity(nf);
            for _ in 0..nf {
                faces.push((c.u()?, [c.u()? as u32, c.u()? as u32, c.u()? as u32]));
            }
            let mut middle = tiers::faces(&mut lod[0], nv, nf)?;
            let mut far = tiers::faces(&mut lod[1], nv, nf)?;
            let original = (views.contains_key(&mesh) || clip.contains_key(&mesh)).then(|| faces.clone());
            self.mesh_tiers(&vs, &mut faces, &mut middle, &mut far)?;
            if let (Some(group), Some(raw)) = (clip.remove(&mesh), original.as_deref()) {
                let part = self.parts.last_mut()?;
                part.groups = group.remap(&vs, raw, &faces, part);
            }
            if let (Some(mask), Some(raw)) = (views.get(&mesh), original) {
                let part = self.parts.last_mut()?;
                if !mask.expand(part, &raw, &faces, &mut self.indices) {
                    eprintln!("scene mesh {mesh} refused directional masks");
                }
            }
        }
        if lod.iter().flatten().any(|q| !q.0.is_empty()) { return None; }
        self.placements(&mut c, ni, pieces, growth, !growth && streams[0].is_some())?;
        let mut spans = Vec::new();
        let mut end = 0;
        for _ in 0..ns {
            let (a, n, lo, hi) = (c.u()?, c.u()?, c.u()?, c.u()?);
            if n == 0 || a < end || hi != 2 || lo > 2 || mask.get(a..a + n)?.iter().any(|&v| v != 0)
            {
                return None;
            }
            end = a + n;
            spans.push((a..end, lo as u8 + 1));
        }
        (c.0.is_empty() && !self.runs.is_empty()).then_some(spans)
    }
}
fn norm(v: [f32; 3]) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>().sqrt()
}

struct Batch5 {
    #[cfg(feature="scene-winner")]
    inventory: visible::residual::Inventory,
    driven: Option<driven::Stream>,
    cards: cards::Draws,
    calibration: bands::Calibration,
    transforms: Vec<Matrix>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    instances: wgpu::Buffer,
    boxes: Vec<([f32; 3], [f32; 3])>,
    mats: Vec<wgpu::BindGroup>,
    parts: Vec<Part>,
    runs: Vec<Run>,
}
pub struct LayerSet {
    #[cfg(feature="scene-winner")]
    resident:visible::residual::Resident,
    pub(in crate::viewer) chunk:usize,
    classifier: Option<driven::Classifier>,
    cache: std::sync::Mutex<visible::Cache>,
    layers: Vec<Batch5>,
    pub growth: bool,
}
impl Draft {
    fn upload(self, ctx: &SceneCtx, textures: &HashMap<u32, Texture>, pages: &mut HashMap<u32, wgpu::BindGroup>) -> Option<Batch5> {
        let limit = ctx.device.limits().max_buffer_size;
        let init = |label, usage, contents: &[u8]| {
            if contents.is_empty() || contents.len() as u64 > limit {
                return None;
            }
            Some(
                ctx.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents,
                        usage,
                    }),
            )
        };
        let mats = self
            .mats
            .iter()
            .map(|m| {
                let t = m.pixels.as_ref().or_else(|| textures.get(&m.page))?;
                if t.w * t.h != t.rgba.len() || t.w == 0 || t.h == 0 {
                    return None;
                }
                // Only references into the immutable scene map share a texture.
                // Embedded pixels can differ even when their page numbers match.
                if m.pixels.is_none() {
                    return Some(pages.entry(m.page).or_insert_with(|| ctx.upload(Some(t), &ctx.sampler)).clone());
                }
                Some(ctx.upload(Some(t), &ctx.sampler))
            })
            .collect::<Option<Vec<_>>>()?;
        // Preserve the original sphere for tier selection. Test the actual geometry's
        // transformed bounds separately, including the independent far PAL part.
        let mut boxes = vec![([0.; 3], [f32::INFINITY; 3]); self.matrices.len()];
        for r in &self.runs {
            for id in r.start..r.end {
                boxes[id as usize] = self.parts[r.mesh].bounds.transform(self.matrices[id as usize]);
            }
            if let Some((_, _, part, slot)) = r.tier {
                boxes[slot as usize] = self.parts[part].bounds.transform(ID);
            }
        }
        Some(Batch5 {
            #[cfg(feature="scene-winner")]
            inventory:visible::residual::Inventory::new(&self,textures),
            driven: None,
            cards: cards::Draws::new(ctx, &self.parts, self.matrices.len()),
            calibration: bands::Calibration::new(ctx, &self.matrices, &self.parts),
            transforms: if self.parts.iter().any(|p| p.groups.is_some() || p.adaptive.is_some()) { self.matrices.clone() } else { Vec::new() },
            boxes,
            vertices: init(
                "P5 vertices",
                wgpu::BufferUsages::VERTEX,
                bytemuck::cast_slice(&self.vertices),
            )?,
            indices: init(
                "P5 indices",
                wgpu::BufferUsages::INDEX,
                bytemuck::cast_slice(&self.indices),
            )?,
            instances: init(
                "P5 instances",
                wgpu::BufferUsages::VERTEX,
                bytemuck::cast_slice(&self.matrices),
            )?,
            mats,
            parts: self.parts,
            runs: self.runs,
        })
    }
    // The far group uses the actual replaced PAL faces, in their world frame.
    // Group bounds and culling remain those of the original near run.
    fn distant(
        &mut self,
        pieces: &[Piece],
        mask: &Mask,
        t: &mut [Mesh],
        s: &mut [shrubs::ShrubInstance],
        b: &mut [ties::LitTie],
        pal: &mut HashMap<u32, usize>,
        prop: bool,
    ) -> Option<()> {
        // The PS2's own faces are another model in other pictures, not a coarser form of this one: no distance in metres hides that.
        #[cfg(feature="scene-winner")]
        if step_rule::on() { return Some(()); }
        for (index, refs) in std::mem::take(&mut self.sources).into_iter().enumerate() {
            if refs.is_empty() {
                continue;
            }
            let r = &self.runs[index];
            let shell = &self.parts[r.mesh].far;
            if !shell.is_empty() && crate::devtune::f32("scene_far_cost",0.)<0.5 { continue; }
            let full = self.parts[r.mesh]
                .spans
                .iter()
                .map(|(_, span)| span.len() / 3)
                .sum::<usize>()
                * (r.end - r.start) as usize;
            let total = refs.iter().map(|&i| pieces[i].count).sum::<usize>();
            // The authored far shell can be more expensive than the original
            // replaced faces. Compare like-for-like counts for the whole run.
            if !shell.is_empty() && total >= shell.iter().map(|(_,ix)|ix.len()/3).sum::<usize>()*(r.end-r.start) as usize {
                continue;
            }
            if total == 0 || total >= full {
                continue;
            }
            let mut raw = Vec::new();
            let mut faces = Vec::new();
            for id in refs {
                let piece = pieces.get(id)?;
                let src = get(piece.at?, t, s, b)?;
                let sel = mask.get(piece.first..piece.first + piece.count)?;
                if src.faces.len() != piece.count || !sel.iter().all(|&x| x == 1) {
                    return None;
                }
                let base = raw.len() as u32;
                for (j, &pos) in src.positions.iter().enumerate() {
                    raw.push(Vertex {
                        pos,
                        uv: src.uvs.get(j).copied().unwrap_or([0.; 2]),
                        normal: src.normals.get(j).copied().unwrap_or([0., 0., 1.]),
                        colour: src
                            .colours
                            .get(j)
                            .copied()
                            .unwrap_or([128.; 4])
                            .map(|x| x / 128.),
                        light: [0.; 4],
                    });
                }
                for &(key, tri) in &src.faces {
                    let mut page = key & mobies::KEY_MASK;
                    if shrubs::key_k(key).is_some() {
                        page &= !shrubs::MATERIAL_BITS;
                    }
                    let mat = *pal.entry(page).or_insert_with(|| {
                        self.mats.push(Material::existing(page));
                        self.mats.len() - 1
                    });
                    faces.push((mat, tri.map(|k| k + base)));
                }
            }
            let part = self.parts.len();
            self.mesh(&raw, &mut faces)?;
            let slot = self.matrices.len() as u32;
            self.matrices.push(ID);
            let (a, z) = if prop { (22., 76.) } else { (34., 125.) };
            self.runs[index].tier = Some((a, z, part, slot));
        }
        Some(())
    }
    // Keep the removed PAL plant faces in the same live draw list at lower settings.
    fn original(&mut self, src: &Mesh, mask: &[u8], pal: &mut HashMap<u32, usize>) -> Option<()> {
        if !mask.iter().any(|&v| v > 1) {
            return Some(());
        }
        let raw: Vec<_> = src
            .positions
            .iter()
            .enumerate()
            .map(|(i, &pos)| Vertex {
                pos,
                uv: src.uvs.get(i).copied().unwrap_or([0.; 2]),
                normal: src.normals.get(i).copied().unwrap_or([0., 0., 1.]),
                colour: src
                    .colours
                    .get(i)
                    .copied()
                    .unwrap_or([128.; 4])
                    .map(|x| x / 128.),
                light: [0.; 4],
            })
            .collect();
        for code in [2, 3] {
            let mut faces = Vec::new();
            for (&(key, face), &v) in src.faces.iter().zip(mask) {
                if v != code {
                    continue;
                }
                let mut page = key & mobies::KEY_MASK;
                if shrubs::key_k(key).is_some() {
                    page &= !shrubs::MATERIAL_BITS;
                }
                let id = *pal.entry(page).or_insert_with(|| {
                    self.mats.push(Material::existing(page));
                    self.mats.len() - 1
                });
                faces.push((id, face));
            }
            if faces.is_empty() {
                continue;
            }
            let mesh = self.parts.len();
            self.mesh(&raw, &mut faces)?;
            let b = self.parts[mesh].bounds;
            let start = self.matrices.len() as u32;
            self.matrices.push(ID);
            self.runs.push(Run {
                mesh,
                start,
                end: start + 1,
                low: 0,
                high: code - 2,
                center: b.center(),
                radius: norm(b.radius()),
                distance: f32::INFINITY,
                tier: None,
            });
        }
        Some(())
    }
}
fn get<'a>(
    (k, i, lod): Place,
    t: &'a mut [Mesh],
    s: &'a mut [shrubs::ShrubInstance],
    b: &'a mut [ties::LitTie],
) -> Option<&'a mut Mesh> {
    match k {
        0 => t.get_mut(i),
        1 => b.get_mut(i)?.lods.get_mut(lod),
        2 => Some(&mut s.get_mut(i)?.mesh),
        _ => None,
    }
}
pub struct Restore(Vec<(Place, Vec<Face>, Vec<u8>)>);
impl Restore {
    fn filter(&mut self, at: Place, mesh: &mut Mesh, mask: &[u8]) {
        let old = std::mem::take(&mut mesh.faces);
        let phase = std::mem::take(&mut mesh.strip_phase);
        for (j, &f) in old.iter().enumerate() {
            if mask.get(j) == Some(&0) {
                mesh.faces.push(f);
                if let Some(&v) = phase.get(j) {
                    mesh.strip_phase.push(v)
                }
            }
        }
        self.0.push((at, old, phase));
    }
    pub fn restore(self, t: &mut [Mesh], s: &mut [shrubs::ShrubInstance], b: &mut [ties::LitTie]) {
        for (at, faces, phase) in self.0 {
            if let Some(m) = get(at, t, s, b) {
                m.faces = faces;
                m.strip_phase = phase;
            }
        }
    }
}
/// The scene layers of a map. The light data and the packet, read beside this, wait for what it decides about the disc's own shape: every way out tells them.
#[allow(clippy::too_many_arguments)]
pub fn stage(
    ctx: &SceneCtx,
    level: usize,
    chunk: usize,
    t: &mut [Mesh],
    s: &mut [shrubs::ShrubInstance],
    b: &mut [ties::LitTie],
    textures: &HashMap<u32, Texture>,
) -> Option<(LayerSet, Restore)> {
    let _said = crate::viewer::own_shape::Decision::begin(level, chunk);
    staged(ctx, level, chunk, t, s, b, textures)
}
#[allow(clippy::too_many_arguments)]
fn staged(
    ctx: &SceneCtx,
    level: usize,
    chunk: usize,
    t: &mut [Mesh],
    s: &mut [shrubs::ShrubInstance],
    b: &mut [ties::LitTie],
    textures: &HashMap<u32, Texture>,
) -> Option<(LayerSet, Restore)> {
    let root = std::path::PathBuf::from(std::env::var_os("RAC_P5_SCENES")?);
    let (pieces, count) = catalog(
        &root.join(format!("data/catalog/{level:02}/mesh.tsv")),
        chunk,
    )?;
    crate::texcensus::pieces(pieces.iter().map(|p| p.at.map_or(0, |a| a.0 as u8)));
    let mut mask = vec![0u8; count];
    let rule=own::Rule::of(level,&pieces,t,s,b).map(std::sync::Arc::new);
    let sheets=own::sheets(level,&pieces,s,textures);
    let panes=std::sync::Arc::new(own::panes(&pieces,s,textures,&sheets));
    let (mut was,mut done)=(vec![0u8; if rule.is_some() {count} else {0}],Vec::new());
    let mut layers = Vec::new();
    let mut pages = HashMap::new();
    let mut growth = false;
    // Never renumber missing layers. The surface table uses a fixed slot per layer.
    for (layer, (owner, name)) in [
        ("A", "buildings"),
        ("B", "kit"),
        ("B", "props"),
        ("B", "plants"),
        ("B", "moss"),
    ]
    .into_iter()
    .enumerate()
    {
        let relative = format!("{owner}/{level:02}/{name}.p5s");
        let replacement = tiers::candidate(name, &relative);
        let p = replacement.as_ref().unwrap_or(&root).join(&relative);
        if !crate::slim::is_file(&p) {
            continue;
        }
        let plant = matches!(name, "plants" | "moss");
        let path = replacement.as_ref().map(|dir| dir.join("lod"))
            .or_else(|| std::env::var_os("RAC_P5_LOD").map(std::path::PathBuf::from))
            .map(|dir| dir.join(format!("{level:02}/{name}.lod")));
        let mid = path.as_deref().and_then(tiers::read);
        let far = path.as_ref().and_then(|p| tiers::read(&p.with_extension("far.lod")));
        let mut load = |lod: [Option<&[u8]>; 2]| {
            if crate::slim::size(&p).ok()? > 512 * 1024 * 1024 {
                return None;
            }
            let mut d = Draft{asset:format!("{owner}/{name}"),own:rule.clone(),panes:panes.clone(),..Default::default()};
            let key = if std::env::var_os("RAC_P5_INDEXED").is_some() {
                layer
            } else {
                5
            };
            let views = sectors::read(path.as_deref(), level, lod[0].is_some());
            let spans = d.parse(
                level,
                &crate::slim::read(&p).ok()?,
                &pieces,
                &mask,
                plant,
                key,
                lod,
                &views,
                &mut clusters::read(path.as_deref(), level),
            )?;
            tiers::assign(&mut d.parts, name, path.as_deref());
            let mut local = vec![0u8; count];
            for (r, v) in &spans {
                local[r.clone()].fill(*v)
            }
            let mut had=vec![0u8;was.len()];
            if let Some(r)=&rule {r.release(&pieces,&mut local,&mut had);}
            for p in panes.iter().filter_map(|&i|pieces.get(i)) {local[p.first..p.first+p.count].fill(0);}
            sheets.keep(&pieces,s,&mut local);
            let mut pal = HashMap::new();
            for piece in &pieces {
                let Some(at) = piece.at else { continue };
                let sel = &local[piece.first..piece.first + piece.count];
                if !sel.iter().any(|&v| v > 0) {
                    continue;
                }
                let m = get(at, t, s, b)?;
                if m.faces.len() != piece.count || m.positions.len() != piece.vertices {
                    return None;
                }
                d.original(m, sel, &mut pal)?;
            }
            if !plant && lod[0].is_some() {
                d.distant(&pieces, &local, t, s, b, &mut pal, name == "props")?;
            }
            #[cfg(feature="scene-winner")]
            d.hold();
            let out=std::mem::take(&mut d.done);
            Some((d.upload(ctx, textures, &mut pages)?, local,had,out))
        };
        let mut result = load([mid.as_deref(), far.as_deref()]);
        if result.is_none() && far.is_some() && mid.is_some() {
            eprintln!("P5 invalid far stream for {}, retrying middle", p.display());
            result = load([mid.as_deref(), None]);
        }
        if result.is_none() && (mid.is_some() || far.is_some()) {
            eprintln!(
                "P5 invalid distance data for {}, retrying full geometry",
                p.display()
            );
            result = load([None, None]);
        }
        let Some((batch, local, had, out)) = result else {
            crate::refused::note(&p, "wrong form or size: the PS2 scenery stays");
            continue;
        };
        for (m, v) in mask.iter_mut().zip(local) {if v!=0 {*m=v;}}
        for (m, v) in was.iter_mut().zip(had) {if v!=0 {*m=v;}}
        if rule.is_some() {done.push((format!("{owner}/{name}"),out));}
        growth |= name == "plants";
        layers.push(batch);
    }
    if layers.is_empty() {
        return None;
    }
    if let Some(rule)=rule.and_then(std::sync::Arc::into_inner) {rule.offer(level,chunk,&pieces,&was,done,t,s,b,textures);}
    let mut restore = Restore(Vec::new());
    for piece in &pieces {
        let Some(at) = piece.at else { continue };
        let sel = &mask[piece.first..piece.first + piece.count];
        if !sel.iter().any(|&v| v != 0) {
            continue;
        }
        let src = get(at, t, s, b).expect("validated survey piece");
        let partial = sel.contains(&0);
        let mut replaced = std::collections::HashSet::new();
        if partial && at.0 == 1 {
            for (&(key, _), &v) in src.faces.iter().zip(sel) {
                if v != 0 {
                    replaced.insert(key);
                }
            }
        }
        restore.filter(at, src, sel);
        if at.0 == 1 {
            for lod in 1..3 {
                let a = (1, at.1, lod);
                let m = get(a, t, s, b).expect("survey LOD");
                let hide = if partial {
                    m.faces
                        .iter()
                        .map(|f| u8::from(replaced.contains(&f.0)))
                        .collect()
                } else {
                    Vec::new()
                };
                restore.filter(a, m, &hide);
            }
        }
    }
    let classifier=driven::Classifier::new(&ctx.device,&mut layers);
    Some((LayerSet { #[cfg(feature="scene-winner")]
    resident:visible::residual::Resident::new(&pieces,t,panes,if sheets.things {sheets.all} else {Default::default()}),chunk, classifier, cache: Default::default(), layers, growth }, restore))
}
mod visible;
#[cfg(feature="scene-winner")]
pub(in crate::viewer) use visible::stands::Stands;
#[cfg(feature="scene-winner")]
pub(in crate::viewer) use visible::residual::redone::Skin;

pub(in crate::viewer) fn boot(device:&wgpu::Device) {
    let _=driven::Classifier::new(device,&mut []);
}
