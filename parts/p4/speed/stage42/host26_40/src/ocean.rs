//! A whole sea standing in the world: everything outside the dry rooms of a level is one body of water with its own bed, plants and fish.
//! It takes the host's finished picture and its depth, draws its own things into the same depth and gives back only the pixels that lie in
//! water, with their true depth, so that the host's panes, sprites and bodies stand before, in or behind it by themselves. ocean.wgsl.
use super::{alloc, cp_pipeline, group, size, texture, Camera, ComputeJob, Data, DrawJob, Renderer};
use wgpu::{util::DeviceExt, *};

/// The files of a set, in the order of their sums.
pub const INPUTS: [&str; 11] = ["counts", "vertices", "indices", "clumps", "flecks", "draw", "Garden_color", "Garden_relief", "sun", "stone", "caustic"];
/// At most this many rooms are looked at for one picture (`leave` in the shader).
pub const ROOMS: usize = 24;
/// Bytes of a corner of a pane: place and metres to its rim, normal and metres along it.
pub const PANE_ROW: u64 = 32;
/// Pictures of a set of its own: side, how many, then for each size from large to small all of them (colour with coverage, slopes with glow).
pub struct Pages { pub side: u32, pub count: u32, pub colour: Vec<Vec<u8>>, pub relief: Vec<Vec<u8>> }
/// What the host says for one picture. Lengths of the rooms in metres of the set.
pub struct View<'a> {
    pub near: f32, pub far: f32,
    pub origin: [f32; 3], pub units: f32,
    /// Two rows each, see `Room` in the shader.
    pub rooms: &'a [[[f32; 4]; 2]],
    /// The eye is in one of them: the water begins at their end. Else the rooms are bodies of water the eye is in, or there are none.
    pub dry: bool,
    pub fog: f32, pub reach: f32, pub deep: f32, pub beams: f32,
    pub response: &'a [[f32; 4]; 4],
}
struct Things {
    vb: Buffer, ib: Buffer, seeds: Buffer, motes: Buffer, args: Buffer, blank: Buffer, live: Buffer, tiles: Buffer, frame: Buffer, rooms: Buffer,
    atlas: TextureView, relief: TextureView, rock: TextureView, sun: TextureView, lens: TextureView, page: TextureView, page_relief: TextureView,
    lin: Sampler, panes: Option<Buffer>,
}
struct Screen {
    opaque: TextureView, way: TextureView, depth: TextureView,
    seed: DrawJob, grid: ComputeJob, choose: ComputeJob, solid: DrawJob, cut: DrawJob, fish: DrawJob, mote: DrawJob, pane: DrawJob,
    beams: ComputeJob, scatter: ComputeJob, compose: ComputeJob, lay: DrawJob,
}
pub struct Ocean { things: Things, light: [f32; 3], counts: [u32; 9], screen: Option<Screen> }

fn module(d: &Device) -> ShaderModule {
    crate::programs::shader(d, ShaderModuleDescriptor { label: Some("standing sea"), source: ShaderSource::Wgsl(include_str!("../ocean.wgsl").into()) })
}
/// What a drawing pass writes.
#[derive(Clone, Copy, PartialEq)]
enum Kind { Seed, Body, Mote, Lay, Pane }
const DRAWS: [(&str, &str, Kind); 6] = [("whole", "seed", Kind::Seed), ("body", "solid", Kind::Body), ("body", "cut", Kind::Body),
    ("mote", "moteLight", Kind::Mote), ("whole", "lay", Kind::Lay), ("pane", "paneLight", Kind::Pane)];
const STEPS: [&str; 5] = ["grid", "choose", "beams", "scatter", "compose"];
fn draw_pipeline(d: &Device, m: &ShaderModule, vs: &str, fs: &str, kind: Kind) -> RenderPipeline {
    let bufs = [Some(VertexBufferLayout { array_stride: 64, step_mode: VertexStepMode::Vertex,
        attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4] })];
    let sheet = [Some(VertexBufferLayout { array_stride: PANE_ROW, step_mode: VertexStepMode::Vertex, attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x4] })];
    let to = |format, blend| Some(ColorTargetState { format, blend, write_mask: ColorWrites::ALL });
    // The coverage of the sea's own bodies stays as it is under a fleck.
    let over = BlendState { color: BlendState::ALPHA_BLENDING.color, alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add } };
    // Light of its own over what shows through; whether the host's response still counts stays as it is.
    let glass = BlendState { color: BlendState::PREMULTIPLIED_ALPHA_BLENDING.color, alpha: over.alpha };
    let own = TextureFormat::Rgba8Unorm;
    let targets: Vec<Option<ColorTargetState>> = match kind {
        Kind::Seed => vec![to(own, None), to(TextureFormat::Rg32Float, None)],
        Kind::Body => vec![to(own, None)],
        Kind::Mote => vec![to(own, Some(over))],
        Kind::Lay => vec![to(TextureFormat::Rgba16Float, None)],
        Kind::Pane => vec![to(TextureFormat::Rgba16Float, Some(glass))],
    };
    crate::programs::render(d, &RenderPipelineDescriptor {
        label: Some(fs), layout: None,
        vertex: VertexState { module: m, entry_point: Some(vs), buffers: match kind { Kind::Body => &bufs, Kind::Pane => &sheet, _ => &[] }, compilation_options: Default::default() },
        fragment: Some(FragmentState { module: m, entry_point: Some(fs), targets: &targets, compilation_options: Default::default() }),
        primitive: Default::default(), multisample: Default::default(), multiview_mask: None, cache: None,
        depth_stencil: Some(DepthStencilState { format: TextureFormat::Depth32Float, depth_write_enabled: Some(!matches!(kind, Kind::Mote | Kind::Pane)),
            depth_compare: Some(if matches!(kind, Kind::Seed | Kind::Lay) { CompareFunction::Always } else { CompareFunction::Greater }),
            stencil: Default::default(), bias: Default::default() }),
    })
}
/// Pipelines only, before a level is loaded.
pub fn boot(d: &Device) {
    let m = module(d);
    for (vs, fs, kind) in &DRAWS { draw_pipeline(d, &m, vs, fs, *kind); }
    for name in STEPS { cp_pipeline(d, &m, name); }
}
fn picture(d: &Device, q: &Queue, bytes: &[&[u8]], side: u32, layers: u32, format: TextureFormat) -> TextureView {
    let t = d.create_texture(&TextureDescriptor { label: Some("standing sea"), size: size(side, side, layers), mip_level_count: bytes.len() as u32,
        sample_count: 1, dimension: TextureDimension::D2, format, usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST, view_formats: &[] });
    for (k, b) in bytes.iter().enumerate() {
        let w = (side >> k).max(1);
        q.write_texture(TexelCopyTextureInfo { mip_level: k as u32, ..t.as_image_copy() }, b,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(b.len() as u32 / (w * layers)), rows_per_image: Some(w) }, size(w, w, layers));
    }
    t.create_view(&TextureViewDescriptor { dimension: Some(if layers > 1 || format == TextureFormat::Rgba8Unorm && bytes.len() > 1 { TextureViewDimension::D2Array } else { TextureViewDimension::D2 }), ..Default::default() })
}
/// Counts, draws and pictures of a set fit each other.
pub fn sound(data: &Data) -> bool {
    let len = |n: &str| data.get(n).map_or(0, |v| v.len() as u64);
    let Some(c) = data.get("counts").filter(|c| c.len() == 36) else { return false };
    let c: [u32; 9] = bytemuck::pod_read_unaligned(c);
    let side = garden_side(data);
    let draws = data["draw"].chunks_exact(20).map(bytemuck::pod_read_unaligned::<[u32; 5]>);
    len("vertices") == u64::from(c[0]) * 64 && len("indices") == u64::from(c[1]) * 4 && len("draw") == u64::from(c[4]) * 20 && c[8] >= 1 && c[8] <= c[3] && c[3] <= c[4]
        && len("clumps") == u64::from(c[5]) * 128 && c[5] >= 1 && len("flecks") == u64::from(c[7]) * 16 && c[7] >= 1 && (1..=4096).contains(&side)
        && len("Garden_color") == u64::from(side).pow(2) * 4 && len("Garden_relief") == len("Garden_color")
        && len("sun") == 1024 * 1024 * 4 && len("stone") == 3 * 1024 * 1024 * 4 && len("caustic") == 2048 * 2048 * 2
        && draws.clone().all(|d| u64::from(d[0]) + u64::from(d[2]) <= u64::from(c[1]) && d[3] <= c[0] && u64::from(d[4]) <= u64::from(c[5]) * 3)
        && data["clumps"].chunks_exact(128).all(|r| (0..3).all(|k| {
            let id = bytemuck::pod_read_unaligned::<f32>(&r[80 + 4 * k..84 + 4 * k]);
            id >= 0. && id < c[4] as f32
        }))
}
fn garden_side(data: &Data) -> u32 { ((data.get("Garden_color").map_or(0, |v| v.len()) / 4) as f64).sqrt() as u32 }

impl Ocean {
    /// `panes`: triangles of `PANE_ROW` a corner, the glass of the dry rooms, may be none. `light`: side of the light map in metres, its lowest metre, its height. `data` passed `sound`.
    pub fn new(d: &Device, q: &Queue, data: &Data, pages: Option<&Pages>, panes: &[u8], light: [f32; 3]) -> Self {
        let buffer = |key: &str, usage| d.create_buffer_init(&util::BufferInitDescriptor { label: Some("standing sea"), contents: &data[key], usage });
        let c8 = TextureFormat::Rgba8Unorm;
        let flat = |name: &str, side| picture(d, q, &[&data[name]], side, 1, c8);
        let grey = [128u8, 128, 255, 0].repeat(5);
        let of = |v: Option<&Vec<Vec<u8>>>| match (v, pages) {
            (Some(l), Some(p)) => picture(d, q, &l.iter().map(|x| &x[..]).collect::<Vec<_>>(), p.side, p.count, c8),
            _ => picture(d, q, &[&grey[..16], &grey[16..]], 2, 1, c8),
        };
        let seeds = buffer("clumps", BufferUsages::STORAGE | BufferUsages::COPY_DST);
        let args = buffer("draw", BufferUsages::INDIRECT | BufferUsages::COPY_DST | BufferUsages::STORAGE);
        let uniform = BufferUsages::UNIFORM | BufferUsages::COPY_DST;
        let things = Things {
            vb: buffer("vertices", BufferUsages::VERTEX), ib: buffer("indices", BufferUsages::INDEX), motes: buffer("flecks", BufferUsages::STORAGE),
            blank: buffer("draw", BufferUsages::COPY_SRC), live: alloc(d, seeds.size() * 3, BufferUsages::STORAGE), args, seeds,
            tiles: alloc(d, u64::from(super::extent::TILES[0] * super::extent::TILES[1]) * 4, BufferUsages::STORAGE),
            frame: alloc(d, 192, uniform), rooms: alloc(d, ROOMS as u64 * 32, BufferUsages::STORAGE | BufferUsages::COPY_DST),
            atlas: flat("Garden_color", garden_side(data)), relief: flat("Garden_relief", garden_side(data)), sun: flat("sun", 1024),
            rock: { let l = stone_sizes(&data["stone"]); picture(d, q, &l.iter().map(|x| &x[..]).collect::<Vec<_>>(), 1024, 3, c8) },
            lens: { let l = net_sizes(&data["caustic"]); picture(d, q, &l.iter().map(|x| &x[..]).collect::<Vec<_>>(), 2048, 1, TextureFormat::Rg8Unorm) },
            page: of(pages.map(|p| &p.colour)), page_relief: of(pages.map(|p| &p.relief)),
            panes: (!panes.is_empty()).then(|| d.create_buffer_init(&util::BufferInitDescriptor { label: Some("standing sea"), contents: panes, usage: BufferUsages::VERTEX })),
            lin: d.create_sampler(&SamplerDescriptor { address_mode_u: AddressMode::Repeat, address_mode_v: AddressMode::Repeat,
                mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, mipmap_filter: MipmapFilterMode::Linear, ..Default::default() }),
        };
        Self { things, light, counts: bytemuck::pod_read_unaligned(&data["counts"]), screen: None }
    }
    /// The rows of `clumps`: the host may move a body.
    pub fn items(&self) -> &Buffer { &self.things.seeds }
    /// The host made its pictures anew.
    pub fn resized(&mut self) { self.screen = None; }

    fn screen(d: &Device, t: &Things, linear: &TextureView, host: &TextureView) -> Screen {
        let m = module(d);
        let s = linear.texture().size();
        let half = size(s.width.div_ceil(2), s.height.div_ceil(2), 1);
        let att = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
        let rw = TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING;
        let make = |s, f, u| texture(d, s, f, u).create_view(&Default::default());
        let opaque = make(s, TextureFormat::Rgba8Unorm, att);
        let way = make(s, TextureFormat::Rg32Float, att);
        let depth = make(s, TextureFormat::Depth32Float, att);
        let beam = make(half, TextureFormat::Rgba16Float, rw);
        let volume = make(half, TextureFormat::Rgba16Float, rw);
        let water = make(s, TextureFormat::Rgba16Float, rw);
        let res = |n: u32| -> (u32, BindingResource) {
            use BindingResource::{Sampler as S, TextureView as T};
            (n, match n {
                0 => t.frame.as_entire_binding(), 1 => t.rooms.as_entire_binding(), 2 => T(host), 3 => t.seeds.as_entire_binding(), 4 => t.args.as_entire_binding(),
                5 | 6 => t.live.as_entire_binding(), 7 => T(&depth), 8 => t.tiles.as_entire_binding(), 9 => T(&way), 10 => T(&t.atlas), 11 => T(&t.relief),
                12 => T(&t.rock), 13 => S(&t.lin), 14 => T(&t.page), 15 => T(&t.page_relief), 16 => t.motes.as_entire_binding(), 17 => T(&t.sun),
                18 | 19 => T(&beam), 20 | 21 => T(&volume), 22 => T(&opaque), 23 => T(&t.lens), 24 => T(linear), _ => T(&water),
            })
        };
        let draw = |k: usize, l: &[u32]| {
            let (vs, fs, kind) = DRAWS[k];
            let p = draw_pipeline(d, &m, vs, fs, kind);
            let g = group(d, &p.get_bind_group_layout(0), l.iter().map(|&n| res(n)).collect());
            (p, g)
        };
        let step = |k: usize, l: &[u32]| {
            let p = cp_pipeline(d, &m, STEPS[k]);
            let g = group(d, &p.get_bind_group_layout(0), l.iter().map(|&n| res(n)).collect());
            (p, g)
        };
        let pane = draw(5, &[0, 13, 17, 23]);
        let (seed, solid, cut, mote, lay, fish) = (draw(0, &[0, 1, 2]), draw(1, &[0, 6, 9, 12, 13]), draw(2, &[0, 6, 9, 10, 11, 12, 13, 14, 15]),
            draw(3, &[0, 9, 16]), draw(4, &[0, 7, 22, 26]), draw(1, &[0, 6, 9, 12, 13]));
        let (grid, choose, beams, scatter, compose) = (step(0, &[0, 7, 8]), step(1, &[0, 3, 4, 5, 8]), step(2, &[0, 7, 9, 13, 17, 18]), step(3, &[0, 19, 20]),
            step(4, &[0, 7, 9, 13, 17, 21, 22, 23, 24, 25]));
        Screen { opaque, way, depth, seed, grid, choose, solid, cut, fish, mote, pane, beams, scatter, compose, lay }
    }

    /// After the host's opaque picture (`r.linear`, `r.depth`), before anything that is laid over it.
    pub fn record(&mut self, d: &Device, q: &Queue, e: &mut CommandEncoder, r: &Renderer, cam: &Camera, v: &View) {
        if self.screen.is_none() { self.screen = Some(Self::screen(d, &self.things, &r.linear, &r.depth)); }
        let Some(s) = &self.screen else { return };
        let t = &self.things;
        let (w, h) = r.size();
        let rooms = &v.rooms[..v.rooms.len().min(ROOMS)];
        let a = |x: [f32; 3], w: f32| [x[0], x[1], x[2], w];
        let eye: [f32; 3] = std::array::from_fn(|k| (cam.eye[k] - v.origin[k]) / v.units);
        let [rg, rs, rl, rf] = *v.response;
        let frame = [a(eye, cam.seconds % 3600.), a(cam.right, cam.jitter[0]), a(cam.up, cam.jitter[1]), a(cam.forward, w as f32 * 0.5 / cam.tan_half[0]),
            [w as f32, h as f32, v.fog, v.reach], [v.near, v.far, v.units, rooms.len() as f32], a(self.light, if v.dry { 1. } else { 0. }),
            [v.deep, v.beams, 26., v.reach.max(60.)], rg, rs, rl, rf];
        q.write_buffer(&t.frame, 0, bytemuck::cast_slice(&frame));
        if !rooms.is_empty() { q.write_buffer(&t.rooms, 0, bytemuck::cast_slice(rooms)); }
        e.copy_buffer_to_buffer(&t.blank, 0, &t.args, 0, t.args.size());
        let step = |e: &mut CommandEncoder, job: &ComputeJob, n: (u32, u32)| {
            let mut p = e.begin_compute_pass(&Default::default());
            p.set_pipeline(&job.0);
            p.set_bind_group(0, &job.1, &[]);
            p.dispatch_workgroups(n.0, n.1, 1);
        };
        let tiles = |n: u32| (w.div_ceil(n), h.div_ceil(n));
        let to = |view, load| Some(RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: Operations { load, store: StoreOp::Store } });
        let depth = |view, load| Some(RenderPassDepthStencilAttachment { view, depth_ops: Some(Operations { load, store: StoreOp::Store }), stencil_ops: None });
        {
            let mut p = e.begin_render_pass(&RenderPassDescriptor { label: Some("sea seed"),
                color_attachments: &[to(&s.opaque, LoadOp::Clear(Color::TRANSPARENT)), to(&s.way, LoadOp::Clear(Color::TRANSPARENT))],
                depth_stencil_attachment: depth(&s.depth, LoadOp::Clear(0.)), ..Default::default() });
            p.set_pipeline(&s.seed.0);
            p.set_bind_group(0, &s.seed.1, &[]);
            p.draw(0..3, 0..1);
        }
        step(e, &s.grid, tiles(16));
        step(e, &s.choose, (self.counts[5].div_ceil(64), 1));
        {
            let mut p = e.begin_render_pass(&RenderPassDescriptor { label: Some("sea bodies"), color_attachments: &[to(&s.opaque, LoadOp::Load)],
                depth_stencil_attachment: depth(&s.depth, LoadOp::Load), ..Default::default() });
            p.set_index_buffer(t.ib.slice(..), IndexFormat::Uint32);
            p.set_vertex_buffer(0, t.vb.slice(..));
            let [_, _, _, cards, all, _, _, motes, solid] = self.counts;
            for (job, from, to) in [(&s.solid, 0, solid), (&s.cut, solid, cards), (&s.fish, cards, all)] {
                if from == to { continue; }
                p.set_pipeline(&job.0);
                p.set_bind_group(0, &job.1, &[]);
                p.multi_draw_indexed_indirect(&t.args, u64::from(from) * 20, to - from);
            }
            p.set_pipeline(&s.mote.0);
            p.set_bind_group(0, &s.mote.1, &[]);
            p.draw(0..6, 0..motes);
        }
        step(e, &s.beams, tiles(16));
        step(e, &s.scatter, tiles(16));
        step(e, &s.compose, tiles(8));
        let mut p = e.begin_render_pass(&RenderPassDescriptor { label: Some("sea over the host"), color_attachments: &[to(&r.linear, LoadOp::Load)],
            depth_stencil_attachment: depth(&r.depth, LoadOp::Load), ..Default::default() });
        p.set_pipeline(&s.lay.0);
        p.set_bind_group(0, &s.lay.1, &[]);
        p.draw(0..3, 0..1);
        if let Some(b) = &t.panes {
            p.set_pipeline(&s.pane.0);
            p.set_bind_group(0, &s.pane.1, &[]);
            p.set_vertex_buffer(0, b.slice(..));
            p.draw(0..(b.size() / PANE_ROW) as u32, 0..1);
        }
    }
}

/// The net of light (two channels, 2048 wide) with its smaller sizes.
fn net_sizes(v: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![v.to_vec()];
    let mut n = 2048usize;
    while n > 8 {
        let (last, m) = (&out[out.len() - 1], n / 2);
        let next = (0..m * m * 2).map(|i| {
            let (x, y, c) = (i / 2 % m, i / 2 / m, i % 2);
            ([0, 1, n, n + 1].iter().map(|o| u32::from(last[(2 * y * n + 2 * x + o) * 2 + c])).sum::<u32>() / 4) as u8
        }).collect();
        out.push(next);
        n = m;
    }
    out
}
/// The three stone pictures with their smaller sizes, each size after the other.
fn stone_sizes(v: &[u8]) -> Vec<Vec<u8>> { smaller(v, 1024, 3, 8, false) }
/// `count` square RGBA pictures lying behind each other -> `sizes` steps of halving. `cover`: a cut-out picture keeps its share of coverage and
/// takes its colour from the covered part only.
pub fn smaller(v: &[u8], side: usize, count: usize, sizes: usize, cover: bool) -> Vec<Vec<u8>> {
    let mut out = vec![v.to_vec()];
    let mut n = side;
    for _ in 1..sizes {
        if n < 2 { break; }
        let last = &out[out.len() - 1];
        let m = n / 2;
        let mut next = vec![0u8; m * m * 4 * count];
        for l in 0..count {
            let (from, to) = (l * n * n * 4, l * m * m * 4);
            for y in 0..m {
                for x in 0..m {
                    let at = [(2 * y * n + 2 * x) * 4, (2 * y * n + 2 * x + 1) * 4, ((2 * y + 1) * n + 2 * x) * 4, ((2 * y + 1) * n + 2 * x + 1) * 4].map(|a| a + from);
                    let alpha: u32 = at.iter().map(|&a| u32::from(last[a + 3])).sum();
                    let o = to + (y * m + x) * 4;
                    for c in 0..3 {
                        next[o + c] = if cover && alpha > 0 { (at.iter().map(|&a| u32::from(last[a + c]) * u32::from(last[a + 3])).sum::<u32>() / alpha) as u8 }
                            else { (at.iter().map(|&a| u32::from(last[a + c])).sum::<u32>() / 4) as u8 };
                    }
                    next[o + 3] = if cover { (alpha * 9 / 32).min(255) as u8 } else { (alpha / 4) as u8 };
                }
            }
        }
        out.push(next);
        n = m;
    }
    out
}
