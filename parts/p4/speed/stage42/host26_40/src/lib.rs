//! Native visibility, skinned geometry, inline ray queries and deferred surface lighting.
//! Callers own the queue and submit the encoder. No file or window access.
use std::collections::BTreeMap;
use wgpu::{util::DeviceExt, *};
pub mod ordered;
pub mod programs;
mod raster;
mod fade;
mod flashes;
mod lava_page;
mod fx_visibility;
mod fill_bound;
mod emitter;
mod relief;
mod preview;
mod coverage;
mod distant; pub mod inside;
pub use distant::Distant;
pub mod props;
pub use emitter::{EmissiveShape, MAX_EMISSIVE_SHAPES};
mod metal;
mod fog; pub mod page_relief; pub mod seams; mod covering; mod own_colour; mod green_paint; mod near_green; mod level_shade; mod plain_finish; mod reach; mod film_light; mod sun_edge; mod lamp_budget; mod frame_words;
mod response;
mod world;
pub use world::WorldFinish;
pub use flashes::{DynamicLight,MAX_DYNAMIC_LIGHTS};
pub mod aperture;
mod lush;
pub mod piece;
pub mod portal;pub mod ocean;
pub use ordered::Ordered;
pub mod extent;
use extent::{groups, quarter};
pub const PASSES: [&str; 16] = [
    "pose",
    "dynamic AS",
    "reset and cull",
    "compact draws",
    "depth and attributes",
    "hero raster",
    "depth tiles 16",
    "depth tiles 64",
    "sun and contacts",
    "materials lights and probes",
    "hero shading",
    "selective RT reflections",
    "volume",
    "bright filter",
    "resolve and grade",
    "temporal AA",
];
pub const MARKS: u32 = PASSES.len() as u32 + 1;
type DrawJob = (RenderPipeline, BindGroup);
type ComputeJob = (ComputePipeline, BindGroup);
/// The last one is the triangle list the rays use: as the drawn one, but the host may leave triangles out.
type MovingMesh = (Option<Blas>, BlasTriangleGeometrySizeDescriptor, Buffer, Buffer, ComputeJob, DrawJob, u32, u32, Buffer);
type ChildMesh = (ComputeJob, DrawJob, Buffer, Buffer, u32, u32, u32);

type Res<'a> = BindingResource<'a>;
pub fn alloc(d: &Device, size: u64, usage: BufferUsages) -> Buffer {
    d.create_buffer(&BufferDescriptor {
        label: None,
        size,
        usage,
        mapped_at_creation: false,
    })
}
fn size(w: u32, h: u32, l: u32) -> Extent3d {
    Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: l,
    }
}
fn texture(d: &Device, s: Extent3d, format: TextureFormat, usage: TextureUsages) -> Texture {
    d.create_texture(&TextureDescriptor {
        label: None,
        size: s,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}
include!("passes37.rs");
mod radiometry;
mod near_shadow;
mod lamp_queue;
pub mod upload;
pub mod tier;
mod shadow_map;
pub mod water_fine;
mod body_page;
mod liquid;
pub mod scenery;
mod set;
pub use set::SceneryMesh;
pub const FEATURES: Features = Features::INDIRECT_FIRST_INSTANCE
    .union(Features::MULTI_DRAW_INDIRECT_COUNT)
    .union(Features::EXPERIMENTAL_RAY_QUERY);
pub type Data = BTreeMap<String, Vec<u8>>;
/// Owned upload payloads. Keys and fixed strides are specified in our notes.
pub struct SceneInputs {
    pub geometry: Data,
    pub room: Data,
    pub actors: bool,
}
impl SceneInputs {
    /// Opt in before constructing the renderer. The empty key is consumed before upload.
    /// Without it the shader module is byte-for-byte the original lighting program.
    pub fn enable_area_lighting(&mut self) {
        self.geometry.insert("area_lighting".into(), Vec::new());
    }
}
#[derive(Clone, Copy)]
pub struct Camera {
    pub eye: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
    pub tan_half: [f32; 2],
    pub jitter: [f32; 2],
    pub seconds: f32,
    pub occlusion: bool,
}
pub type Capture32<'a> = dyn Fn(&mut CommandEncoder, &str, &TextureView) + 'a;
type Encode = Box<
    dyn Fn(
            &mut CommandEncoder,
            Option<(&QuerySet, u32)>,
            usize, bool, bool,
            Option<&Ordered>,
            bool,
            [u32; 2], u32,
            bool, bool, bool, bool,
        &Distant, Option<&Capture32>,
        ) -> u32 + Send
        + Sync,
>;
/// Host identity and offsets into the combined skin palette. Source addresses are
/// capture keys. The caller maps live records to these slots at attachment time.
#[derive(Clone, Copy, Debug)]
pub struct PaletteSpan {
    pub mesh_hash: u64,
    pub instance: u32,
    pub owner_class: u32,
    pub part: u32,
    pub flags: u32,
    pub first_joint: u32,
    pub input_rows: u32,
    pub packed_rows: u32,
    pub append_parents: [u32; 8],
}
fn spans(bytes: &[u8], count: u32) -> Vec<PaletteSpan> {
    assert_eq!(bytes.len() % 72, 0);
    let mut end = 0;
    let mut out = Vec::new();
    for row in bytes.chunks_exact(72) {
        let v: [u32; 16] = std::array::from_fn(|i| {
            u32::from_le_bytes(row[8 + i * 4..12 + i * 4].try_into().unwrap())
        });
        let span = PaletteSpan {
            mesh_hash: u64::from_le_bytes(row[..8].try_into().unwrap()), instance: v[0], owner_class: v[1], part: v[2],
            flags: v[3], first_joint: v[4], input_rows: v[5], packed_rows: v[6],
            append_parents: v[8..].try_into().unwrap(),
        };
        assert!(v[4] == end && v[5] > 0 && v[6] >= v[5] && v[6] - v[5] <= 8);
        assert!(
            span.append_parents[..(v[6] - v[5]) as usize]
                .iter()
                .all(|&j| j < v[5])
        );
        end = end.checked_add(v[6]).unwrap();
        out.push(span);
    }
    assert!(end <= count);
    out
}
pub struct Renderer {
    pub distant:Distant,
    flashes:Vec<DynamicLight>,
    emitters:Vec<EmissiveShape>,
    area_lighting:bool,
    world_response:bool,
    pub palettes: Vec<PaletteSpan>,
    shared_live: bool,
    /// Scene linear colour after fog and reflection resolve, before display grade and bloom.
    pub linear: TextureView,
    taa: bool,
    linear_aa: bool,
    /// Distances in the smoothing history are judged as the last camera saw them (`cam.prev.w` = 2, post.wgsl `filtered`).
    pub moved_history: bool,
    pub instances: Buffer, pub batches: Buffer, pub vertices: Buffer, pub indices: Buffer,
    pub ordered: Option<Ordered>,
    pub extended_timing: bool,
    clip: Option<(f32, f32)>,
    pub colour: Texture,
    pub depth: TextureView,
    pub attributes:TextureView,
    /// Previous minus current non-jittered pixel position. RG16Float, top-left origin.
    pub motion: TextureView,
    pub counters: Buffer,
    pub coverage: Option<Buffer>,
    /// World-space palette. Queue-write before record for real animation.
    pub joints: Option<Buffer>,
    /// Live bind rows (64 bytes), absolute u32 indices, 32-byte page records.
    pub skin: Option<Buffer>,
    pub skin_indices: Option<Buffer>,
    /// The rays' triangle list, same size and layout: the host writes it whenever it writes `skin_indices`.
    pub ray_indices: Option<Buffer>,
    pub pages: Buffer,
    /// 512 square RGBA8 sRGB, eight mips. Only write caller-reserved layers.
    pub bank1: Texture,
    /// [P88 MEMORY] The material library: the other passes of the level read this same picture.
    pub library: TextureView,
    pub live_end: [u32; 2],
    fade_enabled: bool,
    fade_count: u32,
    faded_indices: u32,
    pub diag: Option<Buffer>, pub diag_lamps:Buffer,pub diag_film:Buffer, pub shadow_map:Option<Buffer>,
    frame: Buffer,
    params: Vec<f32>,
    l01: bool, reach: reach::Reach,
    opaque_slots: Vec<usize>,
    previous: Option<Camera>,
    index: usize,
    encode: Encode,
    remake: Remake,
    made: (u32, u32),
    /// Finished width / calculated width under an upscaler, else 1.
    pub detail: f32,
}
/// The pictures of the screen's size.
#[derive(Clone)]
struct Targets {
    depth: TextureView, gb: TextureView, sun: TextureView, resolved: TextureView, radiance: TextureView, spec: TextureView,
    haze: TextureView, linear: TextureView, grade: TextureView, history: [TextureView; 2], output: Texture, out: TextureView,
    velocity: TextureView,
}
type Remake = Box<dyn Fn(&Device, &Queue) -> (Targets, Encode) + Send + Sync>;
/// Check the full source hash before allocating a live slot or suppressing its
/// forward draws. A local page, mesh variant, class or slot is not a source.
/// Unknown sources still require the caller's ordinary coverage checks.
pub fn actor_requires_host(source: u64) -> bool {
    matches!(
        source,
        0x7f57_47e8_bea3_4c02 // head overlay, mixed base and tail draws
            | 0x0edf_6495_7a47_0a92 // companion, resident optics and shell
            | 0xe38c_2629_5d0e_7905 // terminal, selective display emission
    )
}

/// Decode a studio garment vertex (the same layer tag as the forward vertex shader).
/// Keep the material in the page key even if two layers share the same texture.
pub fn costume_uv(uv: [f32; 2]) -> Option<(u32, [f32; 2])> {
    let code = ((uv[0] - 256.) / 8.).round();
    let u = uv[0] - 256. - code * 8.;
    if !(1.0..=31.0).contains(&code) || !uv[1].is_finite() || !(u.abs() < 3.91) {
        return None;
    }
    Some((code as u32, [u, uv[1]]))
}

/// Optional skin vertex word 7 on typed pages. Zero (old layout) is neutral.
/// RGB uses the native 128 = unity convention. All values fit exactly in f32.
pub fn actor_tint(rgb: [u8; 3]) -> f32 {
    1. + u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0]) as f32
}

/// Descriptor info.w for style 47. Linear radiance, per-channel range 0..2.
/// Negative numeric values cannot alias positive mask layer indices.
pub fn actor_emission(rgb: [f32; 3]) -> Option<f32> {
    if !rgb.iter().all(|v| v.is_finite() && (0.0..=2.0).contains(v)) {
        return None;
    }
    let [r, g, b] = rgb.map(|v| (v * 127.5).round() as u8);
    Some(-(u32::from_le_bytes([r, g, b, 0]) as f32))
}

impl Renderer {
    /// Optional capture tap. Copy immediately after record, before changing
    /// any settings or recording another frame. Exact bytes written to frame,
    /// including bit-packed flags and light masks. No readback or allocation.
    /// The caller owns the frame ID and the copy. Does not include page data.
    pub fn recorded_frame_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(self.params.as_slice())
    }

    /// Set all routing bits for a dedicated opaque cast page. Do not share with scenery.
    /// 0 native, 1..31 wardrobe, 32..38 figures, 39 equipment, 40..43 metal,
    /// 44 flat, 45 explicit finish (negative packed roughness/metal/coat in info.w),
    /// 46 opaque tinted tail, 47 explicit linear RGB lamp (see actor_emission).
    pub fn set_actor_page(&mut self, slot: u32, style: u32) -> bool {
        style <= 47 && self.set_page_flags(slot, 0x1080 | (style << 16))
    }

    /// Set exclusive endpoints, including hero geometry. Shared mode only.
    /// Must be set before record. Limits persist until changed.
    pub fn set_live_counts(&mut self, vertex_end: u32, index_end: u32) -> bool {
        if !self.shared_live
            || index_end % 3 != 0
            || (index_end > 0 && vertex_end == 0)
            || vertex_end as u64 * 64 > self.skin.as_ref().unwrap().size()
            || index_end as u64 * 4 > self.skin_indices.as_ref().unwrap().size()
        {
            return false;
        }
        self.fade_count=0;
        self.faded_indices=0;
        self.live_end = [vertex_end, index_end];
        true
    }
    pub fn fade_supported(&self)->bool { self.fade_enabled }
    pub fn fade_submitted(&self)->bool {
        self.faded_indices>0 && self.faded_indices==self.fade_count
    }
    /// Tail of the current, already accepted index stream. Reset at each upload.
    pub fn set_fade_count(&mut self, n:u32) {
        assert!(n==0 || (self.fade_enabled && n%3==0 && n<=self.live_end[1]));
        self.fade_count=n;
    }
    /// The page has holes: a live body draws nothing there (visibility.wgsl `moving_cut`). After the flags were set.
    pub fn set_page_holes(&mut self, slot: u32) {
        if let Some(p) = self.params.get_mut(72 + slot as usize).filter(|_| slot < 2048) { *p = f32::from_bits(p.to_bits() | 0x0400_0000); }
    }
    /// Allow a host-reserved page to take the skinned branch (bit 7).
    pub fn set_page_flags(&mut self, slot: u32, flags: u32) -> bool {
        if slot >= 2048 || slot as u64 * 32 >= self.pages.size() {
            return false;
        }
        self.params[72 + slot as usize] = f32::from_bits(flags);
        true
    }
    /// World-space affine 3x4 matrices, row major. Each slot must be refreshed
    /// before every shared record. Unsubmitted slots collapse to zero area.
    pub fn write_pose(&self, q: &Queue, mesh_hash: u64, instance: u32, rows: &[[f32; 12]]) -> bool {
        let Some(dst) = &self.joints else {
            return false;
        };
        let Some(slot) = self
            .palettes
            .iter()
            .find(|s| s.mesh_hash == mesh_hash && s.instance == instance)
        else {
            return false;
        };
        let n = slot.input_rows as usize;
        let m = slot.packed_rows as usize;
        if (rows.len() != n && rows.len() != m) || rows.iter().flatten().any(|a| !a.is_finite()) {
            return false;
        }
        let mut packed = vec![[0f32; 20]; m];
        for (i, p) in packed.iter_mut().enumerate() {
            let src = if i < rows.len() {
                i
            } else {
                slot.append_parents[i - n] as usize
            };
            p[..12].copy_from_slice(&rows[src]);
        }
        q.write_buffer(dst, slot.first_joint as u64 * 80, bytemuck::cast_slice(&packed));
        true
    }
    /// World-only diffuse multiplier for point flashes. Requires enable_world_response.
    /// Segments, area strips, stage lights, specular and skinned receivers stay unchanged.
    pub fn set_world_point_gain(&mut self, gain: f32) -> bool {
        if !self.world_response || !(1.0..=4.0).contains(&gain) { return false; }
        if self.params[2123] != gain-1.0 {
            self.params[2123] = gain-1.0;
            self.reset_history();
        }
        true
    }
    pub fn l01_enabled(&self) -> bool { self.l01 }
    pub fn l01_set_prefix(&mut self, prefix: &[[f32;4];28]) {
        if self.l01 {
            let at=self.params.len()-112;
            self.params[at..].copy_from_slice(bytemuck::cast_slice(prefix));
        }
    }
    /// Replace the pending frame's emitters. Record drains them, including on an empty next frame.
    pub fn set_dynamic_lights(&mut self, lights:&[DynamicLight])->usize {
        self.flashes.clear();
        self.flashes.extend(lights.iter().copied().filter(DynamicLight::valid).take(MAX_DYNAMIC_LIGHTS));
        self.flashes.len()
    }
    /// Supplemental fixture fills share the tile bins but keep their authored
    /// lighting. Tag the uploaded extent after validating the positive input.
    pub fn append_fill_lights(&mut self, sources: &[DynamicLight]) -> usize {
        let start = self.flashes.len();
        self.flashes.extend(sources.iter().copied().filter(DynamicLight::valid)
            .take(MAX_DYNAMIC_LIGHTS-start)
            .map(|s| DynamicLight { soft_radius: -s.soft_radius, ..s }));
        self.flashes.len() - start
    }

    /// Append nearest-first authored tubes AFTER set_dynamic_lights. Returns the number
    /// added, never evicting flashes. No-op unless SceneInputs::enable_area_lighting ran.
    /// Validation uses ordinary positive units. Only the internal upload tags strip power.
    pub fn append_strip_lights(&mut self, strips: &[DynamicLight]) -> usize {
        if !self.area_lighting { return 0; }
        let before = self.flashes.len();
        let remaining = MAX_DYNAMIC_LIGHTS - before;
        self.flashes.extend(strips.iter().copied()
            .filter(|s| s.valid() && s.half_segment != [0.0; 3])
            .take(remaining)
            .map(|s| DynamicLight { intensity: -s.intensity, ..s }));
        self.flashes.len() - before
    }
    /// Scene-linear RGB multiplier for pages carrying bit 7. Call before record.
    /// Invalid values leave the last valid response and its history unchanged.
    pub fn set_actor_light(&mut self, gain: [f32; 3]) -> bool {
        if !gain.iter().all(|v| v.is_finite() && (0.0..=8.0).contains(v)) { return false; }
        if self.params[2124..2127] != gain {
            self.params[2124..2127].copy_from_slice(&gain);
            self.reset_history();
        }
        true
    }
    /// Optional procedural motion for stored palettes. Off for live joint uploads.
    pub fn set_idle_motion(&mut self, enable: bool) {
        self.params[68] = if enable { 1. } else { 0. };
    }
    /// `cam.params[11].x` = -1: point normals of live bodies follow their faces (visibility.wgsl `encode`). The skins ask that word only for
    /// above / below one half (`set_idle_motion`), so -1 is 0 to them. Not together with idle motion.
    pub fn set_face_normals(&mut self, enable: bool) {
        self.params[68] = if enable { -1. } else { 0. };
    }
    /// False bypasses bloom and the display pass. Read linear, depth and motion.
    pub fn set_receiver_policy(&mut self, dynamic_shadows: bool, pools: bool) {
        self.params[2120] = if dynamic_shadows { 1. } else { 0. };
        self.params[2121] = if pools { 1. } else { 0. };
        self.reset_history();
    }
    /// IDs index the immutable instance table. One write for each changed fixture only.
    pub fn set_fixture_visible(&self, q: &Queue, id: u32, visible: bool) -> bool {
        let at = id as u64 * 96 + 92;
        if at + 4 > self.instances.size() {
            return false;
        }
        q.write_buffer(&self.instances, at, &(if visible { 0f32 } else { -1f32 }).to_le_bytes());
        true
    }
    pub fn set_linear_aa(&mut self, enable: bool) {
        if self.linear_aa != enable {
            self.reset_history();
        }
        self.linear_aa = enable;
        if enable {
            self.taa = false;
        }
    }
    pub fn set_taa(&mut self, enable: bool) {
        if enable {
            self.linear_aa = false;
        }
        if self.taa != enable {
            self.reset_history();
        }
        self.taa = enable;
    }
    /// Reversed [0,1] projection, near = 1, far = 0. None keeps 0.1/z.
    pub fn set_clip_planes(&mut self, planes: Option<(f32, f32)>) {
        if let Some((n, f)) = planes {
            assert!(n > 0. && f > n && f.is_finite());
        }
        if planes != self.clip {
            self.reset_history();
            self.clip = planes;
        }
    }
    pub fn replay_history_state(&self) -> (usize,bool,bool,bool) {
        (self.index, self.previous.is_some(), self.taa, self.linear_aa)
    }

    /// The size of the pictures (`linear`, `depth`, ...).
    pub fn size(&self) -> (u32, u32) { self.made }
    /// New pictures of this size (`extent::fit`), everything of the room stays. True: whoever holds a view of this renderer takes the new one.
    /// The caller has not recorded this frame yet.
    pub fn resize(&mut self, d: &Device, q: &Queue, size: (u32, u32)) -> bool {
        if size == self.made { return false; }
        extent::set(size);
        let (t,encode)=(self.remake)(d,q);
        (self.linear,self.colour,self.depth,self.attributes,self.motion)=(t.linear,t.output,t.depth,t.gb,t.velocity);
        self.encode=encode;
        self.made=size;
        self.index=0;
        self.reset_history();
        true
    }
    pub fn reset_history(&mut self) {
        self.previous = None;
    }
    /// Record one complete view. Submit before recording the next one.
    /// Optional query set needs MARKS consecutive entries from the supplied base.
    pub fn record(
        &mut self,
        q: &Queue,
        e: &mut CommandEncoder,
        c: Camera,
        queries: Option<(&QuerySet, u32)>,
    ) {
        self.record_capture(q, e, c, queries, None);
    }

    pub fn record_capture(&mut self, q: &Queue, e: &mut CommandEncoder, c: Camera,
        queries: Option<(&QuerySet, u32)>, capture: Option<&Capture32>) {
        let p = self.previous.unwrap_or(c);
        let a = &mut self.params;
        // The last entry is tagged iff the pending list has a strip tail. Bins and
        // uniform layout are unchanged. Only the area shader reads counts above 64.
        let has_strips = self.flashes.last().is_some_and(|s| s.intensity < 0.);
        flashes::bin(c,&mut self.flashes,&mut a[..flashes::WORDS]);
        let has_shapes = !self.emitters.is_empty();
        emitter::write(a,&mut self.emitters);
        if has_strips { a[2127] += MAX_DYNAMIC_LIGHTS as f32; }
        a[..3].copy_from_slice(&c.eye);
        a[3] = if c.occlusion { 1. } else { 0. };
        a[4..7].copy_from_slice(&c.right);
        a[7] = c.tan_half[0];
        a[8..11].copy_from_slice(&c.up);
        a[11] = c.tan_half[1];
        a[12..15].copy_from_slice(&c.forward);
        a[16..20].copy_from_slice(&[0., c.jitter[0], c.jitter[1], c.seconds]);
        let dx = (0..3)
            .map(|k| (p.eye[k] - c.eye[k]) * c.right[k])
            .sum::<f32>();
        let stable = (0..3).all(|k| {
            (p.forward[k] - c.forward[k]).abs() < 0.00001
                && (p.right[k] - c.right[k]).abs() < 0.00001
                && (p.eye[k] - c.eye[k] - dx * c.right[k]).abs() < 0.0001
        });
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let skip = *ON.get_or_init(|| std::env::var("RAC_R10_HIZ").as_deref() == Ok("1"));
        // First frame after switching occlusion on has no previous pyramid.
        if (skip && !p.occlusion) || !stable || dx.abs() > 0.10 || c.tan_half != p.tan_half {
            a[3] = 0.;
        }
        a[20..24].copy_from_slice(&[
            dx,
            p.jitter[0],
            p.jitter[1],
            if self.previous.is_none() { 0. } else if self.moved_history { 2. } else { 1. },
        ]);
        a[52..55].copy_from_slice(&p.eye);
        a[56..59].copy_from_slice(&p.right);
        a[59] = p.tan_half[0];
        a[60..63].copy_from_slice(&p.up);
        a[63] = p.tan_half[1];
        a[64..67].copy_from_slice(&p.forward);

        a[extent::SLOT] = extent::bits();
        a[extent::DETAIL] = self.detail;
        a[tier::SLOT] = tier::value();
        let (scale, bias) = self
            .clip
            .map_or((0.1, 0.), |(n, f)| (n * f / (f - n), -n / (f - n)));
        a[55] = scale;
        a[67] = bias;
        a[2122] = if self.linear_aa { 1. } else { 0. };
        a[15] = if self.taa || self.linear_aa { 1. } else { 0. };
        q.write_buffer(&self.frame, 0, bytemuck::cast_slice(a));
        self.faded_indices=(self.encode)(
            e, queries,
            self.index,
            self.taa,
            self.linear_aa,
            self.ordered.as_ref(),
            self.extended_timing,
            self.live_end,self.fade_count,
            self.metal_any(),
            has_shapes,
            !self.opaque_slots.is_empty() && self.opaque_slots.iter().all(|&s| {
                self.params[72 + s].to_bits() & 128 == 0
            }),
            !skip || c.occlusion, &self.distant, capture,
        );
        if self.shared_live {
            e.clear_buffer(self.joints.as_ref().unwrap(), 0, None);
        }
        self.previous = Some(c);
        self.index ^= 1;
    }
    /// Construct persistent pipelines, immutable geometry, lighting and history.
    /// All input payloads are CPU bytes from the caller, including the room BLAS input.
    pub fn new(d: &Device, q: &Queue, input: SceneInputs) -> Self {
        Self::create(d, q, input, None, None, [None;2], None, None)
    }
    pub fn new_shared(d: &Device, q: &Queue, input: SceneInputs, scene: &Tlas) -> Self {
        Self::create(d, q, input, Some(scene), None, [None;2], None, None)
    }
    pub fn new_shared_with_attributes(
        d: &Device,
        q: &Queue,
        input: SceneInputs,
        scene: &Tlas,
        attrs: &Buffer,
    ) -> Self {
        Self::create(d, q, input, Some(scene), Some(attrs), [None;2], None, None)
    }
    pub fn new_shared_with_atlases(d:&Device,q:&Queue,input:SceneInputs,scene:&Tlas,attrs:&Buffer,
        views:[Option<&TextureView>;2]) -> Self {
        Self::create(d,q,input,Some(scene),Some(attrs),views, None, None)
    }
    pub fn with_scenery(d:&Device,q:&Queue,input:SceneInputs,scene:&Tlas,attrs:&Buffer,
        views:[Option<&TextureView>;2],mesh:Option<SceneryMesh>)->Self {
        Self::create(d,q,input,Some(scene),Some(attrs),views,mesh,None)
    }
    pub fn with_currents(d:&Device,q:&Queue,input:SceneInputs,scene:&Tlas,attrs:&Buffer,
        views:[Option<&TextureView>;2],mesh:Option<SceneryMesh>,charts:Option<(&TextureView,&Sampler)>)->Self {
        Self::create(d,q,input,Some(scene),Some(attrs),views,mesh,charts)
    }
    fn create(
        d: &Device,
        q: &Queue,
        input: SceneInputs,
        shared: Option<&Tlas>,
        external: Option<&Buffer>,
        views_shared: [Option<&TextureView>;2], mesh:Option<SceneryMesh>, charts:Option<(&TextureView,&Sampler)>,
    ) -> Self {
        let SceneInputs { geometry: mut data, room, actors } = input;
        let fade_requested=data.remove("cast_fade").is_some() && actors && shared.is_some();
        let grouped = data.remove("grouped_relief").is_some();
        let shapes = data.remove("emissive_shapes").is_some();
        // Match the untouched room signature before response::light_data installs its pointer.
        let l01 = std::env::var("RAC_L01").as_deref()==Ok("1")
            && room.get("lights.bin").and_then(|b| b.get(1038*16..1039*16))
                == Some(bytemuck::cast_slice::<f32,u8>(&[7.,234.,1.,88.]));
        let scenery_level = data.remove("studio_scenery").and_then(|v|v.first().copied());
        let raster = mesh.is_some() && scenery_level.is_some();let light_id=data.remove("lighting_scene").and_then(|v|v.first().copied());
        let physical_shapes = shapes;
        let split_contact = near_shadow::enabled() && std::env::var_os("RAC_E28_TAP").is_none();
        let recipe = programs::Recipe {grouped, physical_shapes, l01, split_contact, scenery_level, raster, light_id};
        let module = |text,shapes| recipe.module(d,text,shapes);
        let source = |text| module(text, shapes);
        let raster_culling = data.remove("raster_culling").is_some();
        let opaque_depth = data.remove("opaque_depth").is_some();
        let vis = source(programs::VIS);
        let gf=coverage::audit().then(||alloc(d,24592,BufferUsages::STORAGE|BufferUsages::COPY_SRC|BufferUsages::COPY_DST));
        let post = source(include_str!("../post.wgsl"));
        let diagnostic= !grouped && !shapes && std::env::var_os("RAC_E28_TAP").is_some()
            && (std::env::var("RAC_R10_TAP").as_deref()!=Ok("1")
                || (!data.contains_key("world_response_35") && !data.contains_key("area_lighting")));
        let diag=diagnostic.then(||alloc(d,32*1024*1024,BufferUsages::STORAGE|BufferUsages::COPY_SRC|BufferUsages::COPY_DST));
        let area_lighting = data.remove("area_lighting").is_some();
        let world_roles = world::take(&mut data);
        let light_code = programs::lighting(diagnostic,world_roles.is_some(),area_lighting);
        let light = source(light_code);
        // Keep grouped relief and the same camera prefix, omit the emitter suffix
        // and specular work on empty frames. Never use a previous frame's count.
        let empty_light = shapes.then(|| module(light_code, false));
        let skin = source(include_str!("../skin.wgsl"));
        let joint_count = if actors {
            bytemuck::cast_slice::<u8, u32>(&data["skin_count"])[2]
        } else {
            0
        };
        let palettes = if actors && data.contains_key("palettes") {
            spans(&data["palettes"], joint_count)
        } else {
            Vec::new()
        };
        let mut counts: Vec<u32> = bytemuck::cast_slice(&data["counts"]).to_vec();
        if actors {
            let sc: Vec<u32> = bytemuck::cast_slice(&data["skin_count"]).to_vec();
            for i in 0..3 {
                counts[3 + i] += sc[3 + i];
                let mut bytes = data.remove(&format!("skin_bank{i}")).unwrap();
                data.get_mut(&format!("bank{i}"))
                    .unwrap()
                    .append(&mut bytes);
            }
            let mut bytes = data.remove("skin_pages").unwrap();
            data.get_mut("pages").unwrap().append(&mut bytes);
        }
        response::adapt(&mut data, actors);
        let borders=seams::buffer(d, q, &data);
        let world_response=world_roles.is_some();
        if let Some(roles) = world_roles { world::adapt(&mut data, roles); } page_relief::tickets(&mut data);lava_page::mark(&mut data,light_id);
        let a = &counts;
        assert!(data["pages"].len() / 32 <= 2048);
        assert_eq!(data["style"].len(), 8384);
        assert_eq!(data["instances"].len(), a[0] as usize * 96);
        assert_eq!(data["batches"].len(), a[1] as usize * 16);
        let (
        ni, nb, geo, ix, ins, instances, batches, candidates, choice, live, tally, args, cnt, hiz, cam, frame, clusters,
        pages, page_handle, classes, lamps, film, attrs, mut owned,
        ) = Self::room_buffers(
        d, q, &data, &room, shared, external, shapes, l01, &counts,
        );
        let (
        views, library, coverage, mask, volume, sampler,
        ) = Self::room_textures(
            d, q, &data, &room, &counts, views_shared,
        );
        let library_out=library.clone();
        let distant=Distant::new(d,&vis,&frame,&ins,&pages,&views,&sampler);
        let (
        cull, compact, split_raster, coarse, solid, opaque_slots, early, leaves,
        ) = Self::visibility(
        d, &data, &vis, &source, &frame, &ins, &batches, &choice, &tally, &hiz, &cnt, &live, &candidates, &args, &cam, &pages,
        &views, &sampler, &distant.inside.ids, raster_culling, opaque_depth, nb, shared, &owned,gf.as_ref(),
        );
        let (
        bank1, bind_handle, index_handle, joint_handle, dynamic, child,
        ) = Self::actor_pipelines(
        d, &data, &room, &views, actors, shared, joint_count, &skin, &vis, &frame, &mut owned, (&pages, &sampler),
        );
        let shadow_map=shadow_map::create(d);
        let counters = cnt.clone();
        let fade_enabled=fade_requested && dynamic.is_some();
        let ray_list=dynamic.as_ref().map(|m|m.8.clone());
        // The room's plant pages are read again for a new size, so only they are kept.
        let reach=reach::Reach::read(&room["lights.bin"]); let room: Data = room.into_iter().filter(|(k,_)|k.starts_with("veg.") || k=="open_sea").collect();
        let world=shared.or(owned.as_ref()).unwrap().clone();
        let charts=charts.map(|(v,s)|(v.clone(),s.clone()));
        let (vertices,indices)=(geo.clone(),ix.clone());
        let (lamps_out,film_out,frame_out,pages_kept,diag_out,shadow_out)=
            (lamps.clone(),film.clone(),frame.clone(),pages.clone(),diag.clone(),shadow_map.clone());
        let remake: Remake = Box::new(move |d: &Device, q: &Queue| {
        let t=Self::targets(d);
        let Targets { depth, gb, sun, resolved, radiance, spec, haze, linear, grade, history, output: _, out, velocity }=t.clone();
        let (tlas,pages,frame)=(&world,&pages_kept,&frame);
        let fine = cp(d, &vis, "tiles", vec![(5, hiz.as_entire_binding()), (8, BindingResource::TextureView(&depth))]);
        let charts=charts.as_ref().map(|(v,s)|(v,s));
        let (
        trace, hero_shade, hero_metal, empty_shade, shade_metal, shade, refl, fog, bright, resolve, aa, linear_aa_pass,
        greenery, composite,
        ) = Self::lighting_passes(
        d, q, &room, tlas, &light, &empty_light, &post, &depth, &gb, &lamps, &sun, &radiance, &volume, &sampler, pages,
        &views, &mask, &classes, &clusters, &coverage, &resolved, &library, area_lighting, &diag, &spec, &attrs, &haze,
        &grade, &linear, &film, &history, &out, &velocity, frame, scenery_level.is_some(), light_id, raster, split_contact, shadow_map.as_ref(), charts, &borders,
        );
        let fade=fade_enabled.then(||fade::Layer::new(d,&spec,&gb,frame));
        let batch=scenery_level.map(|_|set::Batch::new(d,mesh.clone().filter(|_|raster),frame,&spec));
        let encode = Self::frame_encoder(
        early.clone(), solid.clone(), dynamic.clone(), child.clone(), owned.clone(), split_raster.clone(), gb, velocity, depth,
        geo.clone(), ix.clone(), args.clone(), nb, leaves.clone(), cnt.clone(), tally.clone(), cull.clone(),
        ni, compact.clone(), fine, coarse.clone(), trace, empty_shade, shade_metal, shade, actors, hero_metal, hero_shade, refl, fog,
        radiance, history, greenery, composite, bright, resolve, aa, linear_aa_pass, linear, grade, batch, fade,
        );
        (t,encode)
        });
        let (t,encode)=remake(d,q);
        Self {
            shadow_map:shadow_out,distant,linear: t.linear, taa: shared.is_none(), linear_aa: false, moved_history: false, instances, batches, vertices, indices, ordered: None,
            extended_timing: false, clip: None, colour: t.output, depth: t.depth,attributes:t.gb, motion: t.velocity, remake, made: extent::get(), detail: 1.,
            counters, coverage:gf, joints: joint_handle, skin: bind_handle, skin_indices: index_handle, ray_indices: ray_list, pages: page_handle,
            bank1,library:library_out,
            fade_enabled,fade_count:0,faded_indices:0,live_end: [u32::MAX; 2],diag:diag_out,diag_lamps:lamps_out,diag_film:film_out, palettes,
            shared_live: actors && shared.is_some(), frame:frame_out, params: cam, l01, opaque_slots, reach,
            flashes:Vec::with_capacity(MAX_DYNAMIC_LIGHTS),
            emitters:Vec::new(),
            area_lighting, world_response, previous: None, index: 0, encode,
        }
    }
    fn room_buffers(
        d: &Device, q: &Queue, data: &Data, room: &Data, shared: Option<&Tlas>, external: Option<&Buffer>, shapes: bool, l01: bool,
        counts: &Vec<u32>,
    ) -> (
        u32, u32, Buffer, Buffer, Buffer, Buffer, Buffer, Buffer, Buffer, Buffer, Buffer, Buffer, Buffer, Buffer, Vec<f32>,
        Buffer, Buffer, Buffer, Buffer, Buffer, Buffer, Buffer, Buffer, Option<Tlas>,
    ) {
        let a = counts;
        let blob = |name: &str| data[name].as_slice();
        let buffer = |d: &Device, name: &str, usage| {
            d.create_buffer_init(&util::BufferInitDescriptor {
                label: Some(name),
                contents: blob(name),
                usage,
            })
        };
        let room_data = |name: &str| room[name].as_slice();
        let (ni, nb, nl) = (a[0], a[1], a[2]);
        let geo = buffer(&d, "vertices", BufferUsages::VERTEX | BufferUsages::COPY_DST);
        let ix = buffer(&d, "indices", BufferUsages::INDEX | BufferUsages::COPY_DST);
        let ss = BufferUsages::STORAGE;
        let storage = |name| buffer(&d, name, ss);
        let ins = buffer(d, "instances", ss | BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
        let instances = ins.clone();
        let batches = buffer(d, "batches", ss | BufferUsages::COPY_DST);
        let candidates = raster::candidates(d, &data, nl);
        let choice = alloc(d, ni as u64 * 4, ss);
        let live = alloc(&d, nl as u64 * 4, ss);
        let tally = alloc(&d, nb as u64 * 4, ss | BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
        let args = alloc(&d, nb as u64 * 40, ss | BufferUsages::INDIRECT | BufferUsages::COPY_SRC);
        let cnt = alloc(&d, 32, ss | BufferUsages::INDIRECT | BufferUsages::COPY_DST | BufferUsages::COPY_SRC);
        let hiz = alloc(&d, u64::from(extent::TILES[0] * extent::TILES[1] + extent::COARSE[0] * extent::COARSE[1]) * 4, ss);
        let mut cam = vec![0f32; 24];
        cam.extend_from_slice(bytemuck::cast_slice::<u8, f32>(&blob("style")));
        if let Some(extra)=room.get("panel_flags.bin"){
            assert_eq!(extra.len(),8192);
            for (dst,flags) in cam[72..].iter_mut().zip(bytemuck::cast_slice::<u8,u32>(extra)){
                *dst=f32::from_bits(dst.to_bits()|flags);
            }
        }
        cam.extend_from_slice(&[1., 1., 0., 0., 1., 1., 1., 0.]);
        assert_eq!(cam.len(),flashes::BASE);
        cam.resize(flashes::WORDS+metal::WORDS+if shapes {emitter::WORDS} else {0},0.);
        if l01 { cam.resize(cam.len()+112,0.); }
        let frame = alloc(&d, cam.len() as u64 * 4, BufferUsages::UNIFORM | BufferUsages::COPY_DST);
        let clusters = storage("clusters");
        let pages = buffer(d, "pages", ss | BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
        let page_handle = pages.clone();
        let classes = storage("classes");
        let init = |bytes: &[u8], usage| {
            d.create_buffer_init(&util::BufferInitDescriptor {
                label: None,
                contents: bytes,
                usage,
            })
        };
        let lamps = init(&response::light_data(room_data("lights.bin")), ss|BufferUsages::COPY_SRC|BufferUsages::COPY_DST);
        let neutral: [f32; 12] = [1., 1., 1., 1., 1., 1., 1., 1., 1., 0., 0., 0.];
        let film = init(
            data.get("film")
                .map(|v| v.as_slice())
                .unwrap_or(bytemuck::cast_slice(&neutral)),
            ss|BufferUsages::COPY_SRC,
        );
        let update_mode = AccelerationStructureUpdateMode::Build;
        let attrs = if let Some(buf) = external {
            buf.clone()
        } else if shared.is_some() && room.contains_key("hit_attrs") {
            init(room_data("hit_attrs"), ss)
        } else {
            let rt = room_data("room.rt");
            assert_eq!(&rt[..8], b"TRACER02");
            let n = u32::from_le_bytes(rt[8..12].try_into().unwrap()) as usize;
            assert_eq!(rt.len(), 16 + n * 52);
            init(&rt[16 + n * 36..], ss)
        };
        let owned = if shared.is_some() {
            None
        } else {
            let rt = room_data("room.rt");
            let n = u32::from_le_bytes(rt[8..12].try_into().unwrap());
            let positions = init(&rt[16..16 + n as usize * 36], BufferUsages::BLAS_INPUT);
            let sz = BlasTriangleGeometrySizeDescriptor {
                vertex_format: VertexFormat::Float32x3,
                vertex_count: n * 3,
                index_format: None,
                index_count: None,
                flags: AccelerationStructureGeometryFlags::OPAQUE,
            };
            // The room primitive number is also the address into the TRACER02 hit attributes.
            let flags = AccelerationStructureFlags::PREFER_FAST_TRACE;

            let blas = d.create_blas(
                &CreateBlasDescriptor {
                    label: Some("static geometry"),
                    flags,
                    update_mode,
                },
                BlasGeometrySizeDescriptors::Triangles {
                    descriptors: vec![sz.clone()],
                },
            );
            let mut tlas = d.create_tlas(&CreateTlasDescriptor {
                label: None,
                max_instances: 2,
                flags,
                update_mode,
            });
            tlas[0] = Some(TlasInstance::new(
                &blas,
                [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.],
                0,
                1,
            ));
            let mut setup = d.create_command_encoder(&Default::default());
            let entry = BlasBuildEntry {
                blas: &blas,
                geometry: BlasGeometries::TriangleGeometries(vec![BlasTriangleGeometry {
                    size: &sz,
                    vertex_buffer: &positions,
                    first_vertex: 0,
                    vertex_stride: 12,
                    index_buffer: None,
                    first_index: None,
                    transform_buffer: None,
                    transform_buffer_offset: None,
                }]),
            };
            setup.build_acceleration_structures([&entry], [&tlas]);
            q.submit([setup.finish()]);
            Some(tlas)
        };
        (
        ni, nb, geo, ix, ins, instances, batches, candidates, choice, live, tally, args, cnt, hiz, cam, frame, clusters,
        pages, page_handle, classes, lamps, film, attrs, owned,
        )
    }

    fn room_textures(
        d: &Device, q: &Queue, data: &Data, room: &Data, counts: &Vec<u32>,
        views_shared: [Option<&TextureView>; 2],
    ) -> (
        Vec<TextureView>, TextureView, TextureView, TextureView, TextureView, Sampler,
    ) {
        let a = counts;
        let blob = |name: &str| data[name].as_slice();
        let room_data = |name: &str| room[name].as_slice();
        let tex = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC;
        let upload = tex | TextureUsages::COPY_DST;
        let bank = |key: &str,
                    w: u32,
                    l: u32,
                    mip: u32,
                    format: TextureFormat,
                    dim: TextureDimension,
                    bytes: &[u8],
                    skip: u32| {
            let desc = TextureDescriptor {
                label: Some(key),
                size: size(w, if dim == TextureDimension::D3 { 192 } else { w }, l),
                dimension: dim,
                mip_level_count: mip,
                sample_count: 1,
                format,
                usage: upload,
                view_formats: &[],
            };
            upload::texture(d, q, &desc, util::TextureDataOrder::LayerMajor, bytes, skip)
                .create_view(&Default::default())
        };
        use TextureDimension as TD;
        use TextureFormat as F;
        let mut views = Vec::new();
        for (i, w) in [128, 512, 1280].into_iter().enumerate() {
            views.push(bank(
                ["pages 128", "pages 512", "pages 1280"][i],
                w,
                a[i + 3],
                8,
                F::Rgba8UnormSrgb,
                TD::D2,
                &blob(&format!("bank{i}")),
                upload::skipped(upload::step(), i),
            ));
        }
        views.push(page_relief::view(d, q, data, page_relief::skips(upload::step()).0));views.push(page_relief::paint(d, q, data, page_relief::skips(upload::step()).1));
        let raw = room_data("surfaces.bin");
        let header: &[u32] = bytemuck::cast_slice(&raw[..16]);
        let library = upload::texture(
                d, q,
                &TextureDescriptor {
                    label: Some("surfaces"),
                    size: size(header[0], header[1], header[2]),
                    dimension: TD::D2,
                    mip_level_count: header[3],
                    sample_count: 1,
                    format: F::Rgba8Unorm,
                    usage: upload,
                    view_formats: &[],
                },
                util::TextureDataOrder::MipMajor,
                &raw[16..], 0,
            )
            .create_view(&Default::default());

        let coverage = if let Some(view)=views_shared[1] { view.clone() } else if let Some(raw)=room.get("plates.bin"){
        let raw=raw.as_slice();
        let header: &[u32] = bytemuck::cast_slice(&raw[..16]);
        upload::texture(
                d, q,
                &TextureDescriptor {
                    label: Some("plates"),
                    size: size(header[0], header[1], header[2]),
                    dimension: TD::D2,
                    mip_level_count: header[3],
                    sample_count: 1,
                    format: F::Rgba8Unorm,
                    usage: upload,
                    view_formats: &[],
                },
                util::TextureDataOrder::MipMajor,
                &raw[16..], 0,
            )
            .create_view(&Default::default()) } else {library.clone()};

        let mask = bank("surface classes", 256, a[6], 1, F::R8Uint, TD::D2, &blob("mask"), 0);
        let ir = room_data("irradiance.bin");
        let dims: &[u32] = bytemuck::cast_slice(&ir[..16]);
        let volume = if let Some(view)=views_shared[0] { view.clone() } else { upload::texture(
                d, q,
                &TextureDescriptor {
                    label: Some("light volume"),
                    size: size(dims[0], dims[1], dims[2]),
                    dimension: TD::D3,
                    mip_level_count: 1,
                    sample_count: 1,
                    format: F::Rgba8Unorm,
                    usage: upload,
                    view_formats: &[],
                },
                util::TextureDataOrder::LayerMajor,
                &ir[16..], 0,
            )
            .create_view(&Default::default()) };
        let sampler = d.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat, address_mode_v: AddressMode::Repeat, mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear, mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        });
        (
        views, library, coverage, mask, volume, sampler,
        )
    }

    /// Every picture that has the size of the screen (`extent`).
    fn targets(d: &Device) -> Targets {
        let tex = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC;
        use TextureFormat as F;
        let full = size(extent::w(), extent::h(), 1);
        let attachment = tex | TextureUsages::RENDER_ATTACHMENT;
        let depth = texture(d, full, F::Depth32Float, attachment).create_view(&Default::default());
        let gb = texture(d, full, F::Rgba32Uint, attachment).create_view(&Default::default());
        let rw = TextureUsages::STORAGE_BINDING | tex;
        let layer = |w, h, f| texture(d, size(w, h, 1), f, rw).create_view(&Default::default());
        let sun = layer(extent::w(), extent::h(), F::Rgba8Unorm);
        let resolved = layer(extent::w(), extent::h(),F::Rgba8Unorm);
        let radiance = texture(
            d, full,
            F::Rgba16Float,
            rw | TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default());
        let spec=texture(d,full,F::Rgba16Float,rw|TextureUsages::COPY_DST).create_view(&Default::default());
        let haze = layer(quarter().0, quarter().1, F::Rgba16Float);
        let linear = texture(
            d, full,
            F::Rgba16Float,
            rw | TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default());
        let grade = layer(extent::w(), extent::h(), F::Rgba16Float);
        let history = [layer(extent::w(), extent::h(), F::Rgba16Float), layer(extent::w(), extent::h(), F::Rgba16Float)];
        let output = texture(d, full, F::Rgba8Unorm, rw | TextureUsages::COPY_SRC);
        let out = output.create_view(&Default::default());
        let velocity = texture(d, full, F::Rg16Float, attachment).create_view(&Default::default());
        Targets { depth, gb, sun, resolved, radiance, spec, haze, linear, grade, history, output, out, velocity }
    }

    fn visibility(
        d: &Device, data: &Data, vis: &ShaderModule, source: &impl Fn(&'static str) -> ShaderModule, frame: &Buffer,
        ins: &Buffer, batches: &Buffer, choice: &Buffer, tally: &Buffer, hiz: &Buffer, cnt: &Buffer, live: &Buffer,
        candidates: &Buffer, args: &Buffer, cam: &Vec<f32>, pages: &Buffer, views: &Vec<TextureView>, sampler: &Sampler,
        alone: &Buffer, raster_culling: bool, opaque_depth: bool, nb: u32, shared: Option<&Tlas>, owned: &Option<Tlas>,gf:Option<&Buffer>,
    ) -> (
        ComputeJob, ComputeJob,
        Option<(Buffer, ComputeJob, ComputeJob)>, ComputeJob, DrawJob, Vec<usize>, Option<DrawJob>, DrawJob,
    ) {
        let ss = BufferUsages::STORAGE;
        use BindingResource::{Sampler as S, TextureView as V};
        let u = || frame.as_entire_binding();
        let buf = Buffer::as_entire_binding;
        let cull = cp(
            &d,
            &vis,
            "cull",
            vec![
                (0, u()), (1, buf(&ins)), (2, buf(&batches)), (19, buf(&choice)), (4, buf(&tally)), (5, buf(&hiz)),
                (7, buf(&cnt)), (22, buf(alone)),
            ].into_iter().chain(gf.map(|b|(21,buf(b)))).collect(),
        );
        let compact = cp(
            &d,
            &vis,
            "compact",
            vec![
                (2, buf(&batches)), (3, buf(&live)), (4, buf(&tally)), (19, buf(&choice)), (20, buf(&candidates)),
                (6, buf(&args)), (7, buf(&cnt)),
            ],
        );
        let split_raster = (raster_culling && nb <= 65535).then(|| {
            let module = source(programs::SPLIT);
            let prefix = alloc(d, 4, ss | BufferUsages::INDIRECT);
            let bounds = raster::boxes(d, &data);
            let split = cp(d, &module, "split_opaque", vec![
                (6, buf(&args)), (7, buf(&cnt)), (17, buf(&prefix)),
            ]);
            let trim = cp(d, &module, "trim_opaque", vec![
                (0, u()), (1, buf(&ins)), (2, buf(&batches)), (3, buf(&live)),
                (5, buf(&hiz)), (6, buf(&args)), (7, buf(&cnt)), (17, buf(&prefix)), (18, buf(&bounds)),
            ]);
            (prefix, split, trim)
        });
        let coarse = cp(&d, &vis, "coarse", vec![(5, buf(&hiz))]);
        let input = || vec![(0, u()), (1, buf(&ins)), (9, buf(&live))];
        let mut opaque=input();
        // A primary rock range needs the closest-hit test. Leave ordinary rooms
        // on the regular solid path when their signed page table has no such range.
        let gated=cam[72..2120].iter().any(|v|v.to_bits() & (1u32<<31)!=0);
        if let Some(b)=gf.filter(|_|gated){opaque.push((21,buf(b)));}
        if gated { opaque.push((16,shared.or(owned.as_ref()).unwrap().as_binding())); }
        let solid = rp(&d, &vis, "vertex", if gated {"solid"}else{"moving_solid"}, false, opaque);
        let opaque_slots = if opaque_depth && !gated {
            raster::slots(&data)
        } else { Vec::new() };
        let early = (!opaque_slots.is_empty()).then(|| {
            let module = source(programs::EARLY);
            rp(d, &module, "vertex", "opaque_static", false, input())
        });
        let mut bind = input();
        if let Some(b)=gf{bind.push((21,buf(b)));}
        bind.extend([
            (10, buf(&pages)), (11, V(&views[0])), (12, V(&views[1])), (13, V(&views[2])), (14, S(&sampler)),
        ]);
        let leaves = rp(&d, &vis, "vertex", "cutout", false, bind);
        (
        cull, compact, split_raster, coarse, solid, opaque_slots, early, leaves,
        )
    }

    fn actor_pipelines(
        d: &Device, data: &Data, room: &Data, views: &Vec<TextureView>, actors: bool, shared: Option<&Tlas>,
        joint_count: u32, skin: &ShaderModule, vis: &ShaderModule, frame: &Buffer, owned: &mut Option<Tlas>, (pages, sampler): (&Buffer, &Sampler),
    ) -> (
        Texture, Option<Buffer>, Option<Buffer>, Option<Buffer>, Option<MovingMesh>, Option<ChildMesh>,
    ) {
        let ss = BufferUsages::STORAGE;
        let blob = |name: &str| data[name].as_slice();
        let buffer = |d: &Device, name: &str, usage| {
            d.create_buffer_init(&util::BufferInitDescriptor {
                label: Some(name),
                contents: blob(name),
                usage,
            })
        };
        let init = |bytes: &[u8], usage| {
            d.create_buffer_init(&util::BufferInitDescriptor {
                label: None,
                contents: bytes,
                usage,
            })
        };
        let update_mode = AccelerationStructureUpdateMode::Build;
        let u = || frame.as_entire_binding();
        let buf = Buffer::as_entire_binding;
        let bank1 = views[1].texture().clone();
        let mut bind_handle = None;
        let mut index_handle = None;
        let mut joint_handle = None;
        let dynamic = if actors {
            let input = buffer(d, "skin", ss | BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
            bind_handle = Some(input.clone());
            let joints = if shared.is_some() {
                alloc(d, 80 * joint_count as u64, ss | BufferUsages::COPY_SRC | BufferUsages::COPY_DST)
            } else {
                buffer(d, "joints", ss | BufferUsages::COPY_SRC | BufferUsages::COPY_DST)
            };
            joint_handle = Some(joints.clone());
            let iv = buffer(
                d,
                "skin_indices",
                BufferUsages::INDEX | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            );
            index_handle = Some(iv.clone());
            let rays = buffer(d, "skin_indices", BufferUsages::BLAS_INPUT | BufferUsages::COPY_DST);
            let nv = (input.size() / 64) as u32;
            let count = (iv.size() / 4) as u32;
            let posed = alloc(d, nv as u64 * 32, BufferUsages::VERTEX | ss | BufferUsages::BLAS_INPUT);
            let last = alloc(d, nv as u64 * 16, ss);
            let skinning = cp(
                d,
                &skin,
                "skin",
                vec![
                    (0, u()), (1, buf(&input)), (2, buf(&joints)), (3, buf(&posed)), (4, buf(&last)),
                ],
            );
            let raster = rp(d, &vis, "moving", "moving_cut", false, vec![(0, u()), (15, buf(&last)), (10, buf(pages)),
                (12, BindingResource::TextureView(&views[1])), (14, BindingResource::Sampler(sampler))]);
            let descriptor = BlasTriangleGeometrySizeDescriptor {
                vertex_format: VertexFormat::Float32x3,
                vertex_count: nv,
                index_format: Some(IndexFormat::Uint32),
                index_count: Some(count),
                flags: AccelerationStructureGeometryFlags::OPAQUE,
            };
            let obj = owned.as_mut().map(|tlas| {
                let obj = d.create_blas(
                    &CreateBlasDescriptor {
                        label: Some("animated"),
                        flags: AccelerationStructureFlags::PREFER_FAST_BUILD,
                        update_mode,
                    },
                    BlasGeometrySizeDescriptors::Triangles {
                        descriptors: vec![descriptor.clone()],
                    },
                );
                tlas[1] = Some(TlasInstance::new(
                    &obj,
                    [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.],
                    1,
                    2,
                ));
                obj
            });
            Some((obj, descriptor, posed, iv, skinning, raster, nv, count, rays))
        } else {
            None
        };
        // A rigid child can share a parent palette without sharing its lifetime
        // with the host's variable-length moving draw buffer.
        let child = joint_handle.as_ref().and_then(|joints| {
            if room.contains_key("host_children") {return None;}
            let (bind, index, end) = response::attachment(&data)?;
            let input = init(&bind, ss);
            let iv = init(index, BufferUsages::INDEX);
            let n = (bind.len()/64) as u32;
            let posed = alloc(d, n as u64*32, BufferUsages::VERTEX | ss);
            let last = alloc(d, n as u64*16, ss);
            let sk = cp(d,&skin,"skin",vec![(0,u()),(1,buf(&input)),(2,buf(joints)),
                                           (3,buf(&posed)),(4,buf(&last))]);
            let draw = rp(d,&vis,"moving","moving_solid",false,vec![(0,u()),(15,buf(&last))]);
            Some((sk,draw,posed,iv,n,(index.len()/4) as u32,end))
        });
        (
        bank1, bind_handle, index_handle, joint_handle, dynamic, child,
        )
    }

    fn lighting_passes(
        d: &Device, q: &Queue, room: &Data, tlas: &Tlas, light: &ShaderModule, empty_light: &Option<ShaderModule>,
        post: &ShaderModule, depth: &TextureView, gb: &TextureView, lamps: &Buffer, sun: &TextureView,
        radiance: &TextureView, volume: &TextureView, sampler: &Sampler, pages: &Buffer, views: &Vec<TextureView>,
        mask: &TextureView, classes: &Buffer, clusters: &Buffer, coverage: &TextureView, resolved: &TextureView,
        library: &TextureView, area_lighting: bool, diag: &Option<Buffer>, spec: &TextureView, attrs: &Buffer,
        haze: &TextureView, grade: &TextureView, linear: &TextureView, film: &Buffer, history: &[TextureView; 2],
        out: &TextureView, velocity: &TextureView, frame: &Buffer, scenery_enabled:bool, light_id:Option<u8>, raster:bool, split_contact:bool, shadow:Option<&Buffer>, charts:Option<(&TextureView,&Sampler)>, borders:&Buffer,
    ) -> (
        ComputeJob, ComputeJob, ComputeJob, Option<[lamp_queue::Dispatch; 2]>, lamp_queue::Dispatch, lamp_queue::Dispatch, ComputeJob, ComputeJob,
        ComputeJob, ComputeJob, [ComputeJob; 2], [ComputeJob; 2], Option<lush::Lush>, ordered::Composite,
    ) {
        let tex = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC;
        use TextureFormat as F;
        let rw = TextureUsages::STORAGE_BINDING | tex;
        let layer = |w, h, f| texture(&d, size(w, h, 1), f, rw).create_view(&Default::default());
        use BindingResource::{Sampler as S, TextureView as V};
        let u = || frame.as_entire_binding();
        let buf = Buffer::as_entire_binding;
        let base = || vec![(0, u()), (1, V(&depth)), (2, V(&gb)), (3, buf(&lamps))];
        let mut b = base();
        b.extend([(4, tlas.as_binding()), (5, V(&sun))]);
        if raster { b.push((17,V(spec))); }
        let (trace,near) = near_shadow::sun(d,&light,b,split_contact,pages);
        let mut b = base();
        b.extend([
            (4,tlas.as_binding()),(6, V(&sun)), (7, V(&radiance)), (8, V(&volume)), (9, S(&sampler)), (10, buf(&pages)),
            (11, V(&views[0])), (12, V(&views[1])), (13, V(&views[2])), (14, V(&mask)), (15, buf(&classes)),
            (21, buf(&clusters)), (22, V(&coverage)), (23, V(&resolved)), (20, V(&library)), (36, V(&views[3])), (37, V(&views[4])),
        ]);
        if seams::on() { b.push((38, buf(borders))); }
        if let Some(view)=&near {b.push((26,V(view)));} if !area_lighting && let Some(buf28)=&diag{b.push((55,buf(buf28)));}
        if let Some(map)=shadow {b.push((32,buf(map)));}
        let (hero_shade,hero_metal,empty_shade,shade_metal,shade) =
            lamp_queue::create(d,light,empty_light,tlas,b,light_id);
        let mut b = base();
        b.extend([
            (4, tlas.as_binding()), (16, V(&radiance)), (17, V(&spec)), (24, V(&resolved)), (18, buf(&attrs)),
            (8, V(&volume)), (9, S(&sampler)), (20, V(&library)),
        ]);
        if scenery_enabled { b.push((22, V(coverage))); }
        let refl = cp(&d, &light, "gloss", b);
        let fog = cp(
            &d,
            &light,
            "aerial",
            vec![
                (0, u()), (1, V(&depth)), (3, buf(&lamps)), (8, V(&volume)), (9, S(&sampler)), (19, V(&haze)),
            ],
        );
        let bloom = layer(quarter().0, quarter().1, F::Rgba16Float);
        let bright = cp(&d, &post, "bright", vec![(0, u()), (2, V(&radiance)), (5, S(&sampler)), (12, V(&bloom))]);
        let resolve = cp(
            &d,
            &post,
            "resolve",
            vec![
                (0, u()), (1, V(&depth)), (2, V(&radiance)), (3, V(&spec)), (4, V(&haze)), (5, S(&sampler)),
                (6, V(&grade)), (11, V(&gb)), (13, V(&bloom)), (15, V(&linear)), (16, buf(&film)), (17, buf(&lamps)),
            ],
        );
        let aa = [0, 1].map(|i| {
            cp(
                &d,
                &post,
                "taa",
                vec![
                    (0, u()), (1, V(&depth)), (5, S(&sampler)), (7, V(&grade)), (8, V(&history[1 - i])),
                    (9, V(&history[i])), (10, V(&out)), (14, V(&velocity)),
                ],
            )
        });

        let linear_aa_pass = [0, 1].map(|i| {
            cp(
                &d,
                &post,
                "linearAA",
                vec![
                    (0, u()), (1, V(&depth)), (5, S(&sampler)), (7, V(&grade)), (8, V(&history[1 - i])),
                    (9, V(&history[i])), (15, V(&linear)), (14, V(&velocity)),
                ],
            )
        });

        let greenery = lush::Lush::new(d,q,&room,&frame,&sun,&sampler,&lamps);
        let composite = ordered::Composite::new(d, &frame, &depth, &lamps, tlas, &attrs, &library, &sampler, &views[1], room.contains_key("open_sea"), charts);
        (
        trace, hero_shade, hero_metal, empty_shade, shade_metal, shade, refl, fog, bright, resolve, aa, linear_aa_pass,
        greenery, composite,
        )
    }

    fn frame_encoder(
        early: Option<DrawJob>, solid: DrawJob, dynamic: Option<MovingMesh>, child: Option<ChildMesh>, owned: Option<Tlas>,
        split_raster: Option<(Buffer, ComputeJob, ComputeJob)>, gb: TextureView, velocity: TextureView, depth: TextureView,
        geo: Buffer, ix: Buffer, args: Buffer, nb: u32, leaves: DrawJob, cnt: Buffer, tally: Buffer, cull: ComputeJob,
        ni: u32, compact: ComputeJob, fine: ComputeJob, coarse: ComputeJob, trace: ComputeJob,
        empty_shade: Option<[lamp_queue::Dispatch; 2]>, shade_metal: lamp_queue::Dispatch, shade: lamp_queue::Dispatch, actors: bool,
        hero_metal: ComputeJob, hero_shade: ComputeJob, refl: ComputeJob, fog: ComputeJob, radiance: TextureView,
        history: [TextureView; 2], greenery: Option<lush::Lush>, composite: ordered::Composite, bright: ComputeJob,
        resolve: ComputeJob, aa: [ComputeJob; 2], linear_aa_pass: [ComputeJob; 2], linear: TextureView, grade: TextureView, batch:Option<set::Batch>, fade:Option<fade::Layer>,
    ) -> Encode {
        Box::new(
            move |e: &mut CommandEncoder,
                  timing: Option<(&QuerySet, u32)>,
                  index: usize,
                  taa: bool,
                  linear_aa: bool,
                  orders: Option<&Ordered>,
                  extended: bool,
                  live_end: [u32; 2], fade_count:u32,
                  metal: bool,
                  has_shapes: bool,
                  use_early: bool, make_hiz: bool, distant:&Distant, capture: Option<&Capture32>| {
                let solid = if use_early { early.as_ref().unwrap() } else { &solid };
                let mark = |e: &mut CommandEncoder, j: u32| {
                    if let Some((set, base)) = timing {
                        e.write_timestamp(set, base + j);
                    }
                };
                mark(e, 0);
                if let Some((_, _, _, _, sk, _, nv, _, _)) = &dynamic {
                    if live_end[0] != 0 {
                        compute(e, sk, (*nv).min(live_end[0]).div_ceil(64), 1);
                    }
                }
                if let Some((sk,_,_,_,nv,_,end)) = &child {
                        if live_end[0]>=*end && live_end[1]>0 {
                            compute(e,sk,(*nv).div_ceil(64),1);
                        }
                    }
                    mark(e, 1);
                if let Some((Some(obj), desc, posed, _, _, _, _, _, rays)) = &dynamic {
                    let entry = BlasBuildEntry {
                        blas: obj,
                        geometry: BlasGeometries::TriangleGeometries(vec![BlasTriangleGeometry {
                            size: desc,
                            vertex_buffer: posed,
                            first_vertex: 0,
                            vertex_stride: 32,
                            index_buffer: Some(rays),
                            first_index: Some(0),
                            transform_buffer: None,
                            transform_buffer_offset: None,
                        }]),
                    };
                    e.build_acceleration_structures([&entry], [owned.as_ref().unwrap()]);
                }
                mark(e, 2);
                let mut faded=0;
                let base=[live_end[0],live_end[1]-fade_count];
                let render = |e: &mut CommandEncoder, first: Option<&Buffer>| {
                    Self::visibility_pass(e,first,split_raster.is_some(),&gb,&velocity,&depth,&geo,&ix,&args,
                        nb,solid,&leaves,&cnt,timing,&dynamic,&child,base,distant);
                };
                e.clear_buffer(&tally, 0, None);
                e.clear_buffer(&cnt, 0, None);
                compute(e, &cull, ni.div_ceil(64), 1);
                mark(e, 3);
                compute(e, &compact, nb.min(65534) + 1, nb.div_ceil(65534));
                mark(e, 4);
                if let Some((prefix, split, trim)) = &split_raster {
                    compute(e, split, 1, 1);
                    render(e, Some(prefix));
                    compute(e, &fine, groups(16).0, groups(16).1);
                    compute(e, trim, nb, 2);
                }
                render(e, None);
                mark(e, 6);
                if make_hiz { compute(e, &fine, groups(16).0, groups(16).1); }
                mark(e, 7);
                if make_hiz { compute(e, &coarse, groups(512).0, groups(512).1); }
                mark(e, 8);
                compute(e, &trace, groups(8).0, groups(8).1);
                mark(e, 9);
                let world_light = match (&empty_shade, has_shapes) {
                    (Some(pair), false) => &pair[metal as usize],
                    _ if metal => &shade_metal,
                    _ => &shade,
                };
                world_light.draw(e);
                mark(e, 10);
                if actors {
                    let actor=if metal { &hero_metal } else { &hero_shade };
                    compute(e,actor,groups(8).0, groups(8).1);
                    if fade_count>0 {
                        let section=base[1]..live_end[1];
                        faded=fade.as_ref().unwrap().draw(e,dynamic.as_ref().unwrap(),section,
                            &gb,&velocity,&depth,&radiance,&trace,actor);
                    }
                }
                mark(e, 11);
                if let Some(s)=&batch {s.record(e,&gb,&velocity,&depth);}
                compute(e, &refl, groups(8).0, groups(8).1);
                if let Some(s)=&batch {s.cover(e,&radiance);}
                mark(e, 12);
                compute(e, &fog, groups(32).0, groups(32).1);
                mark(e, 13);
                if let Some(tap) = capture {
                    tap(e, "pre_colour", &radiance);
                    tap(e, "pre_depth", &depth);
                    tap(e, "history_in", &history[1-index]);
                    tap(e, "attributes", &gb);
                }
                if let Some(garden)=greenery.as_ref(){garden.record(e,&radiance,&depth);}
                if let Some(tap) = capture { tap(e, "garden_colour", &radiance); }
                if let Some(o) = orders {
                    composite.draw(e, &radiance, o, true);
                }
                if extended {
                    mark(e, 14);
                }
                if let Some(tap) = capture { tap(e, "water_colour", &radiance); }
                if let Some(o) = orders {
                    composite.draw(e, &radiance, o, false);
                }
                if extended {
                    mark(e, 15);
                }
                if let Some(tap) = capture {
                    tap(e, "post_colour", &radiance);
                    tap(e, "post_depth", &depth);
                }
                let offset = if extended { 2 } else { 0 };
                if taa {
                    compute(e, &bright, groups(32).0, groups(32).1);
                }
                mark(e, 14 + offset);
                compute(e, &resolve, groups(8).0, groups(8).1);
                mark(e, 15 + offset);
                if taa {
                    compute(e, &aa[index], groups(8).0, groups(8).1);
                }
                if linear_aa {
                    compute(e, &linear_aa_pass[index], groups(8).0, groups(8).1);
                }
                if let Some(o)=orders { composite.seal(e,&depth,o); }
                mark(e, 16 + offset);
                if let Some(tap) = capture {
                    tap(e, "history_out", &history[index]);
                    tap(e, "linear", &linear);
                    tap(e, "motion", &velocity);
                    tap(e, "grade", &grade);
                }
                faded
            },
        )
    }
}

/// Numeric skin word 7 on picture pages. Split UV seams before packing.
/// Base UVs stay in words 8 and 9. Use the base page gain for pigment tint.
pub fn actor_picture_uv(uv: [f32; 2]) -> Option<f32> {
    if !uv.iter().all(|x| (0.0..=1.0).contains(x)) { return None; }
    let [u,v] = uv.map(|x| (x*4095.0).round() as u32);
    Some((1 + u + (v << 12)) as f32)
}

impl Renderer {
    /// Link36 subject lighting on a dedicated wardrobe page. No global lighting change.
    pub fn set_subject_page(&mut self, slot: u32, style: u32) -> bool {
        (1..=30).contains(&style) && self.set_page_flags(slot, 0x401080 | (style << 16))
    }

    /// Base descriptor info.w = -(first+1). The next three reserved descriptors
    /// start at first. They must be private to this material or identically animated.
    pub fn set_picture_page(&mut self, slot: u32, first: u32) -> bool {
        if first > 2045 || (first..=first+2).contains(&slot)
            || (first as u64 + 3)*32 > self.pages.size() { return false; }
        self.set_page_flags(slot, 0x301080)
    }
}

/// A terminal is eligible only when every required picture is resident and
/// ordered draws remain covered. The old conservative predicate is unchanged.
pub fn actor_requires_host_with_picture(source: u64, ready: bool) -> bool {
    actor_requires_host(source) && !(ready && source == 0xe38c_2629_5d0e_7905)
}

