//! Local-space portal renderer. All buffers are provided by the caller.
use super::{DrawJob, ComputeJob, Data, extent, alloc, compute, cp, group, size, texture};
use wgpu::{util::DeviceExt, *};
type Res<'a> = BindingResource<'a>;
pub const INPUTS: [&str; 12] = [
    "counts",
    "vertices",
    "indices",
    "clumps",
    "flecks",
    "draw",
    "station",
    "Garden_color",
    "Garden_relief",
    "sun",
    "stone",
    "caustic",
];
pub struct Portal {
    pub colour: Texture,
    pub depth: TextureView,
    pub draws: Buffer,
    /// The rows of all bodies out there (32 floats each); one that moves is written again (`TURN`).
    pub items: Buffer,
    /// The game's bubbles of this picture (`set_air`) and how many.
    air: Buffer,
    air_count: std::sync::Arc<std::sync::atomic::AtomicU32>,
    frame: Buffer,
    encode: Box<dyn Fn(&mut CommandEncoder, Option<(&QuerySet, u32)>) + Send + Sync>,
}
/// Most bubbles of the game in one window (`Portal::set_air`).
pub const AIR: usize = 1500;
fn upload(
    d: &Device,
    q: &Queue,
    bytes: &[u8],
    w: u32,
    l: u32,
    format: TextureFormat,
) -> TextureView {
    let s = size(w, w, l);
    let t = texture(d, s, format, TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST);

    let stride = bytes.len() as u32 / (w * l);
    q.write_texture(
        t.as_image_copy(),
        &bytes,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(stride),
            rows_per_image: Some(w),
        },
        s,
    );
    t.create_view(&Default::default())
}
fn rp_pipeline(
    d: &Device,
    m: &ShaderModule,
    vs: &str,
    fs: &str,
    alpha: bool,
) -> RenderPipeline {
    let layout = VertexBufferLayout {
        array_stride: 64,
        step_mode: VertexStepMode::Vertex,
        attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4],
    };
    let bufs = [Some(layout)];
    let target = ColorTargetState {
        format: TextureFormat::Rgba8Unorm,
        blend: alpha.then_some(BlendState::ALPHA_BLENDING),
        write_mask: ColorWrites::ALL,
    };
    let p = crate::programs::render(d, &RenderPipelineDescriptor {
        label: Some(fs),
        layout: None,
        vertex: VertexState {
            module: m,
            entry_point: Some(vs),
            buffers: if alpha { &[] } else { &bufs },
            compilation_options: Default::default(),
        },
        fragment: Some(FragmentState {
            module: m,
            entry_point: Some(fs),
            targets: &[Some(target)],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
        depth_stencil: Some(DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: Some(!alpha),
            depth_compare: Some(CompareFunction::Greater),
            stencil: Default::default(),
            bias: Default::default(),
        }),
    });
    p
}
fn rp(
    d: &Device,
    m: &ShaderModule,
    vs: &str,
    fs: &str,
    alpha: bool,
    res: Vec<(u32, Res)>,
) -> (RenderPipeline, BindGroup) {
    let p = rp_pipeline(d, m, vs, fs, alpha);
    let b = group(d, &p.get_bind_group_layout(0), res);
    (p, b)
}

impl Portal {
    /// The game's bubbles out there: place in the window's own metres and radius.
    pub fn set_air(&self, q: &Queue, bubbles: &[[f32; 4]]) {
        let n = bubbles.len().min(AIR);
        if n > 0 { q.write_buffer(&self.air, 0, bytemuck::cast_slice(&bubbles[..n])); }
        self.air_count.store(n as u32, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn record(
        &self,
        q: &Queue,
        e: &mut CommandEncoder,
        view: &[[f32; 4]; 7],
        timing: Option<(&QuerySet, u32)>,
    ) {
        q.write_buffer(&self.frame, 0, bytemuck::cast_slice(view));
        (self.encode)(e, timing);
    }
    pub fn new(d: &Device, q: &Queue, data: &Data, station_geometry: bool) -> Self {
        let (
        geo, opt, arr, nstation, split, batches, nobj, nparticles, vb, ib, seeds, motes, args, live, tiles, frame, opaque,
        depth, beams, volume, water, out, result, pal, garden, relief, sun, rocks, lens, sampler,
        ) = Self::portal_resources(
        d, q, data, station_geometry,
        );
        let bodies = seeds.clone();
        let (geo_air, water_out) = (geo.clone(), water.clone());
        let (
        station, reef, solid, cards, particles, reduce, cull, shafts, scatter, resolve, glass,
        ) = Self::portal_jobs(
        d, geo, opt, &frame, sampler, pal, live, garden, relief, rocks, motes, &args, &depth, tiles, seeds, beams, lens,
        volume, &opaque, water, result, sun,
        );
        let depth_out = depth.clone();
        let air = alloc(d, AIR as u64 * 16, BufferUsages::STORAGE | BufferUsages::COPY_DST);
        let bubbles = rp(d, &geo_air, "air_v", "air_f", true, vec![(0, frame.as_entire_binding()), (12, air.as_entire_binding())]);
        let air_count = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let shown = air_count.clone();
        let draws = args.clone();
        let items = bodies;
        // The draw list with no instances. `tiles_cs` zeroes a counter only where the picture has a tile (`extent::TILES` is wider), so the
        // others grew with every frame.
        let blank = d.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: &data["draw"],
            usage: BufferUsages::COPY_SRC,
        });
        let encode = Box::new(
            move |e: &mut CommandEncoder, timing: Option<(&QuerySet, u32)>| {
                let render = |e: &mut CommandEncoder,
                              pass: &(RenderPipeline, BindGroup),
                              idx: u32| {
                    let clear = idx == 0;
                    let mut p = e.begin_render_pass(&RenderPassDescriptor {
                        label: None,
                        color_attachments: &[Some(RenderPassColorAttachment {
                            view: &opaque,
                            depth_slice: None,
                            resolve_target: None,
                            ops: Operations {
                                load: if clear {
                                    LoadOp::Clear(Color {
                                        r: 0.02,
                                        g: 0.19,
                                        b: 0.36,
                                        a: 1.,
                                    })
                                } else {
                                    LoadOp::Load
                                },
                                store: StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                            view: &depth,
                            depth_ops: Some(Operations {
                                load: if clear {
                                    LoadOp::Clear(0.)
                                } else {
                                    LoadOp::Load
                                },
                                store: StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        ..Default::default()
                    });
                    p.set_pipeline(&pass.0);
                    p.set_bind_group(0, &pass.1, &[]);
                    if idx == 3 {
                        p.draw(0..6, 0..nparticles);
                        return;
                    }
                    p.set_index_buffer(ib.slice(..), IndexFormat::Uint32);
                    p.set_vertex_buffer(0, vb.slice(..));
                    match idx {
                        0 => {
                            if station_geometry {
                                p.draw_indexed(0..nstation, 0, 0..1);
                            }
                        }
                        1 => {
                            p.multi_draw_indexed_indirect(&args, 20, arr[8] - 1);
                            p.set_pipeline(&cards.0);
                            p.set_bind_group(0, &cards.1, &[]);
                            p.multi_draw_indexed_indirect(&args, arr[8] as u64 * 20, split - arr[8]);
                        }
                        _ => {
                            p.multi_draw_indexed_indirect(&args, split as u64 * 20, batches - split)
                        }
                    }
                };

                let mark = |e: &mut CommandEncoder, i: u32| {
                    if let Some((set, base)) = timing {
                        e.write_timestamp(set, base + i);
                    }
                };
                mark(e, 0);
                render(e, &station, 0);
                mark(e, 1);
                e.copy_buffer_to_buffer(&blank, 0, &args, 0, args.size());
                compute(e, &reduce, extent::groups(16).0, extent::groups(16).1);
                mark(e, 2);
                compute(e, &cull, nobj.div_ceil(64), 1);
                mark(e, 3);
                render(e, &solid, 1);
                mark(e, 4);
                render(e, &reef, 2);
                mark(e, 5);
                render(e, &particles, 3);
                mark(e, 6);
                compute(e, &shafts, extent::groups(16).0, extent::groups(16).1);
                mark(e, 7);
                compute(e, &scatter, extent::groups(16).0, extent::groups(16).1);
                mark(e, 8);
                compute(e, &resolve, extent::groups(8).0, extent::groups(8).1);
                let n = shown.load(std::sync::atomic::Ordering::Relaxed);
                if n > 0 {
                    let keep = Operations { load: LoadOp::Load, store: StoreOp::Store };
                    let mut p = e.begin_render_pass(&RenderPassDescriptor {
                        label: Some("window air"),
                        color_attachments: &[Some(RenderPassColorAttachment { view: &water_out, depth_slice: None, resolve_target: None, ops: keep })],
                        depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                            view: &depth,
                            depth_ops: Some(Operations { load: LoadOp::Load, store: StoreOp::Store }),
                            stencil_ops: None,
                        }),
                        ..Default::default()
                    });
                    p.set_pipeline(&bubbles.0);
                    p.set_bind_group(0, &bubbles.1, &[]);
                    p.draw(0..6, 0..n);
                }
                mark(e, 9);
                compute(e, &glass, extent::groups(8).0, extent::groups(8).1);
                mark(e, 10);
            },
        );
        Self {
            colour: out,
            depth: depth_out,
            draws,
            items,
            air,
            air_count,
            frame,
            encode,
        }
    }
    fn portal_resources(
        d: &Device, q: &Queue, data: &Data, station_geometry: bool,
    ) -> (
        ShaderModule, ShaderModule, Vec<u32>, u32, u32, u32, u32, u32, Buffer, Buffer, Buffer, Buffer, Buffer, Buffer,
        Buffer, Buffer, TextureView, TextureView, TextureView, TextureView, TextureView, Texture, TextureView, TextureView,
        TextureView, TextureView, TextureView, TextureView, TextureView, Sampler,
    ) {
        let (geo,opt) = modules(d);
        let buffer = |device: &Device, key: &str, usage| {
            device.create_buffer_init(&util::BufferInitDescriptor {
                label: None,
                contents: &data[key],
                usage,
            })
        };
        let arr: Vec<u32> = bytemuck::cast_slice(&data["counts"]).to_vec();
        let (nstation, split, batches, nobj, nparticles) = (arr[2], arr[3], arr[4], arr[5], arr[7]);
        let vb = buffer(&d, "vertices", BufferUsages::VERTEX);
        let ib = buffer(&d, "indices", BufferUsages::INDEX);
        let seeds = buffer(&d, "clumps", BufferUsages::STORAGE | BufferUsages::COPY_DST);
        let motes = buffer(&d, "flecks", BufferUsages::STORAGE);
        let args = buffer(
            &d,
            "draw",
            BufferUsages::INDIRECT
                | BufferUsages::COPY_DST
                | BufferUsages::STORAGE
                | BufferUsages::COPY_SRC,
        );
        let live = alloc(&d, seeds.size() * 3, BufferUsages::STORAGE);
        let tiles = alloc(&d, u64::from(extent::TILES[0] * extent::TILES[1]) * 4, BufferUsages::STORAGE);
        let frame = alloc(&d, 112, BufferUsages::UNIFORM | BufferUsages::COPY_DST);
        let rw = TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING;
        let att = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
        let c8 = TextureFormat::Rgba8Unorm;
        let half = TextureFormat::Rgba16Float;
        let full = size(extent::w(), extent::h(), 1);
        let small = size(extent::w().div_ceil(2), extent::h().div_ceil(2), 1);
        let view = |s, format, u| texture(&d, s, format, u).create_view(&Default::default());
        let opaque = view(full, c8, att);
        let depth = view(full, TextureFormat::Depth32Float, att);
        let beams = view(small, half, rw);
        let volume = view(small, half, rw);
        let water = view(full, c8, rw | TextureUsages::RENDER_ATTACHMENT);
        let out = texture(&d, full, c8, rw | TextureUsages::COPY_SRC);
        let result = out.create_view(&Default::default());
        let load = |name: &str, w| upload(&d, &q, &data[name], w, 1, c8);
        let pal = if station_geometry {
            load("station", 4096)
        } else {
            upload(d,q,&[0,0,0,255],1,1,c8)
        };
        let garden_width=((data["Garden_color"].len()/4) as f64).sqrt() as u32;
        let garden = load("Garden_color", garden_width);
        let relief = load("Garden_relief", garden_width);
        let sun = load("sun", 1024);
        let rocks = upload(&d, &q, &data["stone"], 1024, 3, c8);
        let lens = upload(&d, &q, &data["caustic"], 2048, 1, TextureFormat::Rg8Unorm);
        let sampler = d.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        (
        geo, opt, arr, nstation, split, batches, nobj, nparticles, vb, ib, seeds, motes, args, live, tiles, frame, opaque,
        depth, beams, volume, water, out, result, pal, garden, relief, sun, rocks, lens, sampler,
        )
    }

    fn portal_jobs(
        d: &Device, geo: ShaderModule, opt: ShaderModule, frame: &Buffer, sampler: Sampler, pal: TextureView, live: Buffer,
        garden: TextureView, relief: TextureView, rocks: TextureView, motes: Buffer, args: &Buffer, depth: &TextureView,
        tiles: Buffer, seeds: Buffer, beams: TextureView, lens: TextureView, volume: TextureView, opaque: &TextureView,
        water: TextureView, result: TextureView, sun: TextureView,
    ) -> (
        DrawJob, DrawJob, DrawJob, DrawJob, DrawJob, ComputeJob, ComputeJob, ComputeJob, ComputeJob, ComputeJob, ComputeJob,
    ) {
        use BindingResource::{Sampler as S, TextureView as T};
        let time = || frame.as_entire_binding();
        let samp = || S(&sampler);
        let station = rp(&d, &geo, "station_v", "station_f", false, vec![(0, time()), (5, T(&pal)), (9, samp())]);
        let reef = rp(
            &d,
            &geo,
            "vertex",
            "reef_f",
            false,
            vec![
                (0, time()),
                (4, live.as_entire_binding()),
                (6, T(&garden)),
                (7, T(&relief)),
                (8, T(&rocks)),
                (9, samp()),
            ],
        );
        let solid = rp(
            &d,
            &geo,
            "vertex",
            "solid_f",
            false,
            vec![
                (0, time()),
                (4, live.as_entire_binding()),
                (8, T(&rocks)),
                (9, samp()),
            ],
        );
        let cards = rp(
            &d,
            &geo,
            "vertex",
            "card_f",
            false,
            vec![
                (0, time()),
                (4, live.as_entire_binding()),
                (6, T(&garden)),
                (7, T(&relief)),
                (9, samp()),
            ],
        );
        let particles = rp(&d, &geo, "particle_v", "particle_f", true, vec![(0, time()), (12, motes.as_entire_binding())]);
        let reduce = cp(
            &d,
            &geo,
            "tiles_cs",
            vec![
                (2, args.as_entire_binding()),
                (10, T(&depth)),
                (11, tiles.as_entire_binding()),
            ],
        );
        let cull = cp(
            &d,
            &geo,
            "cull",
            vec![
                (0, time()),
                (1, seeds.as_entire_binding()),
                (2, args.as_entire_binding()),
                (3, live.as_entire_binding()),
                (11, tiles.as_entire_binding()),
            ],
        );
        let shafts = cp(
            &d,
            &opt,
            "shafts",
            vec![
                (0, time()),
                (1, T(&depth)),
                (2, T(&sun)),
                (3, samp()),
                (4, T(&beams)),
                (13, tiles.as_entire_binding()),
            ],
        );
        let scatter = cp(&d, &opt, "scatter", vec![(0, time()), (5, T(&beams)), (6, T(&volume))]);
        let resolve = cp(
            &d,
            &opt,
            "caustics",
            vec![
                (0, time()),
                (1, T(&depth)),
                (2, T(&sun)),
                (3, samp()),
                (7, T(&volume)),
                (8, T(&opaque)),
                (9, T(&lens)),
                (10, T(&water)),
            ],
        );
        let glass = cp(
            &d,
            &opt,
            "glass",
            vec![
                (1, T(&depth)),
                (2, T(&sun)),
                (3, samp()),
                (0, time()),
                (9, T(&lens)),
                (11, T(&water)),
                (12, T(&result)),
            ],
        );
        (
        station, reef, solid, cards, particles, reduce, cull, shafts, scatter, resolve, glass,
        )
    }
}

/// Projected aperture triangles supplied by the host. Record after the host HDR
/// resolve and before the host's ordered effects. The portal uses local metres.
pub struct Window {
    pipeline: RenderPipeline,
    group: BindGroup,
    triangles: Buffer,
    vertices: u32,
}
impl Window {
    fn pipeline(d: &Device) -> RenderPipeline {
        let code = crate::programs::shader(d, ShaderModuleDescriptor {
            label: None,
            source: ShaderSource::Wgsl(include_str!("../window.wgsl").into()),
        });
        let pipeline = crate::programs::render(d, &RenderPipelineDescriptor {
            label: Some("aperture"),
            layout: None,
            vertex: VertexState {
                module: &code,
                entry_point: Some("opening"),
                compilation_options: Default::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: 16,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex_attr_array![0=>Float32x4],
                })],
            },
            fragment: Some(FragmentState {
                module: &code,
                entry_point: Some("pane"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
        });
        pipeline
    }

    pub fn new(d: &Device, portal: &Portal, max_vertices: u32) -> Self {
        let pipeline = Self::pipeline(d);
        let group = group(
            d,
            &pipeline.get_bind_group_layout(0),
            vec![(
                0,
                BindingResource::TextureView(&portal.colour.create_view(&Default::default())),
            )],
        );
        Self {
            pipeline,
            group,
            triangles: alloc(
                d,
                max_vertices as u64 * 16,
                BufferUsages::VERTEX | BufferUsages::COPY_DST,
            ),
            vertices: 0,
        }
    }
    pub fn upload(&mut self, q: &Queue, clip: &[[f32; 4]]) {
        assert!(clip.len() % 3 == 0 && clip.len() as u64 * 16 <= self.triangles.size());
        self.vertices = clip.len() as u32;
        if self.vertices > 0 {
            q.write_buffer(&self.triangles, 0, bytemuck::cast_slice(clip));
        }
    }
    pub fn record(&self, e: &mut CommandEncoder, linear: &TextureView, depth: &TextureView) {
        if self.vertices == 0 {
            return;
        }
        let mut p = e.begin_render_pass(&RenderPassDescriptor {
            label: Some("aperture"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: linear,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: None,
                stencil_ops: None,
            }),
            ..Default::default()
        });
        p.set_pipeline(&self.pipeline);
        p.set_bind_group(0, &self.group, &[]);
        p.set_vertex_buffer(0, self.triangles.slice(..));
        p.draw(0..self.vertices, 0..1);
    }
}

/// Eleven portal marks and a twelfth mark after optional host composition.
pub const PORTAL_MARKS: u32 = 12;
pub const PORTAL_PASSES: [&str; 11] = [
    "station", "depth", "cull", "opaque", "reef", "school", "shafts",
    "scattering", "resolve", "glass", "aperture",
];
impl Portal {
    /// World-space glass from this frame. None or empty clears the stale aperture.
    /// Optional target pair is (linear RGBA16F, finite reverse D32F). When absent,
    /// only the remote colour is rendered. A false result records no timing marks.
    pub fn record_visible(
        &self, q: &Queue, e: &mut CommandEncoder, window: &mut Window,
        basis: super::aperture::PortalBasis, camera: &super::Camera,
        near: f32, far: f32, glass: Option<&[[f32;3]]>,
        targets: Option<(&TextureView, &TextureView)>,
        timing: Option<(&QuerySet, u32)>,
    ) -> bool {
        window.upload(q, &[]);
        let Some(glass) = glass else { return false; };
        let Some(projection) = basis.project(camera,near,far,glass) else { return false; };
        if projection.clip.is_empty() || projection.clip.len() as u64 * 16 > window.triangles.size() {
            return false;
        }
        window.upload(q,&projection.clip);
        self.record(q,e,&projection.lens,timing);
        if let Some((colour,depth))=targets { window.record(e,colour,depth); }
        if let Some((set,base))=timing { e.write_timestamp(set,base+11); }
        true
    }
}

fn modules(d:&Device) -> (ShaderModule,ShaderModule) {
        let source = |text: &'static str| {
            crate::programs::shader(d, ShaderModuleDescriptor {
                label: None,
                source: ShaderSource::Wgsl(super::relief::review_source(text.into())),
            })
        };
        let geo = source(include_str!("../reef.wgsl"));
        let opt = source(concat!(include_str!("../glass.wgsl"),"\n",include_str!("../lagoon.wgsl")));
    (geo,opt)
}

pub(super) fn boot(d:&Device) {
    let (geo,opt) = modules(d);
    for (vs,fs,alpha) in [
        ("station_v","station_f",false), ("vertex","reef_f",false),
        ("vertex","solid_f",false), ("vertex","card_f",false),
        ("particle_v","particle_f",true), ("air_v","air_f",true),
    ] { rp_pipeline(d,&geo,vs,fs,alpha); }
    for entry in ["tiles_cs","cull"] {super::cp_pipeline(d,&geo,entry);}
    for entry in ["shafts","scatter","caustics","glass"] {super::cp_pipeline(d,&opt,entry);}
    Window::pipeline(d);
}
