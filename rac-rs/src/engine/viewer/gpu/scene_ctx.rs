//! SceneCtx (the device handles of the scene build) and its texture upload and batching, with the Gpu wrappers around it.

use super::*;

impl Gpu {
	pub fn ctx(&self) -> SceneCtx {
		self.make_scene_ctx(false)
	}

	/// Only for new material slots on the drawing thread. This queue
	/// shares the presenter's pending list, gate and submission order.
	pub(super) fn ctx_for_fresh(&self) -> SceneCtx {
		self.make_scene_ctx(self.queue.defers_writes())
	}

	fn make_scene_ctx(&self, deferred: bool) -> SceneCtx {
		crate::vram::window((self.config.width, self.config.height), self.real_size());
		let queue = if deferred { self.presenter.gated() } else { GatedQueue::immediate(self.queue.sync().clone()) };
		SceneCtx { charts: self.waterfx.flow_textures().map(|(v, s)| (v.clone(), s.clone())), studio_level: std::cell::Cell::new(usize::MAX), device: self.device.clone(), queue, sampler: self.sampler.clone(), wrap_samplers: self.wrap_samplers.clone(), tex_layout: self.tex_layout.clone(), tex_log: std::cell::RefCell::new(None), prop_alpha: Default::default(), repl: Default::default(), repl_pending: Default::default(), repl_cap: Default::default(), repl_origs: Default::default(), orig_on: Default::default(), extra_origs: Default::default(), bindless_layout: self.bindless.as_ref().map(|b| b.layout.clone()), paced: false }
	}

	#[track_caller]
	pub fn upload(&self, t: Option<&Texture>, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
		self.ctx().upload(t, sampler)
	}

	#[track_caller]
	pub fn upload_texture(&self, t: Option<&Texture>) -> wgpu::BindGroup {
		self.ctx().upload_texture(t)
	}

	pub(in crate::viewer) fn upload_chain(&self, chain: &[Texture], sampler: &wgpu::Sampler) -> wgpu::BindGroup {
		self.ctx().upload_chain(chain, sampler)
	}

	#[track_caller]
	pub(in crate::viewer) fn batch(&self, meshes: &[&Mesh], colours: Option<&[Vec<[f32; 4]>]>, ordered: bool, textures: &HashMap<u32, Texture>, bind: &mut Vec<wgpu::BindGroup>, slots: &mut HashMap<u32, usize>) -> (Batch, [f32; 3], [f32; 3], Vec<Vertex>) {
		self.ctx().batch(meshes, colours, ordered, textures, bind, slots)
	}
}

/// `buffer` of `bytes` (rounded up to 4, at least 4) for data written later (copyable: `append_props` grows the prop
/// buffers by a GPU copy).
pub(super) fn sized_buffer(device: &wgpu::Device, label: &str, bytes: usize, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let usage = if matches!(label,"indices"|"actor indices"|"cast index bank") && usage.contains(wgpu::BufferUsages::INDEX)
        && (crate::devtune::f32("shadow_casters",0.) > 0.5 || crate::devtune::f32("omni_clip",0.) > 0.5) {
        usage | wgpu::BufferUsages::STORAGE
    } else { usage };
	device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: super::buffer_fit::clamp_size(device, label, (bytes as u64).max(4).next_multiple_of(4)), usage: usage | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false })
}

pub(super) fn push_mesh_vertices(m: &Mesh, mi: usize, colours: Option<&[Vec<[f32; 4]>]>, verts: &mut Vec<Vertex>, lo: &mut [f32; 3], hi: &mut [f32; 3]) {
	// Moby origin (w 1), or the world fog class tag in w (-1 tfrag, -2 shrub, -3 tie; instance centre in xyz).
	let origin = m.lit.as_ref().map_or([0.0; 4], |l| {
		let c = [l.sphere[0], l.sphere[1], l.sphere[2]];
		match l.kind {
			LitKind::Moby => [c[0], c[1], c[2], 1.0],
			_ if colours.is_some() => [0.0; 4],
			LitKind::Tfrag => [0.0, 0.0, 0.0, -1.0],
			LitKind::Shrub => [l.origin[0], l.origin[1], l.origin[2], -2.0],
			LitKind::Tie => [c[0], c[1], c[2], -3.0],
		}
	});
	// A moby mesh keeps its decoded vertex normals (retail VU0 prog0 lights with them, our notes REN-5c); other
	// meshes sum their face normals.
	let normals = m.vertex_normals();
	// [PC] fire light (flit.wgsl): a terrain vertex carries its retail per-position normal (terrain.rs `fragment_colours`: authored,
	// smooth across the strips, facing out) in the unused light xyz; `vs_tfrag` hands it to the fire term alone. The face sums above
	// are flat per strip and some strips wind the other way.
	let tf_n = m.lit.as_ref().filter(|l| l.kind == LitKind::Tfrag && colours.is_none() && l.normals.len() == m.positions.len()).map(|l| &l.normals);
	for (i, p) in m.positions.iter().enumerate() {
		for j in 0..3 {
			lo[j] = lo[j].min(p[j]);
			hi[j] = hi[j].max(p[j]);
		}
		// Baked world colours (PS2 bytes, 0x80 = 1.0) are flagged with alpha -2 for the shader.
		let colour = match (colours, m.colours.get(i)) {
			(Some(c), _) => c[mi][i],
			(None, Some(b)) => [b[0] / 128.0, b[1] / 128.0, b[2] / 128.0, -2.0],
			(None, None) => [1.0, 1.0, 1.0, -1.0],
		};
		let light = tf_n.map_or(origin, |n| [n[i][0], n[i][1], n[i][2], origin[3]]);
		verts.push(Vertex { pos: *p, uv: m.uvs[i], normal: normals[i], colour, light });
	}
}

/// Index and draw layout of `Gpu::batch_instances`: each mesh's faces grouped by texture key (ascending), meshes in order.
/// Returns the index buffer, the draws as (key, first index, index count), and per mesh its range in the draw list and its
/// vertex range.
pub(super) fn instance_layout(meshes: &[&Mesh]) -> (Vec<u32>, Vec<(u32, u32, u32)>, Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>) {
	let (mut indices, mut draws, mut ranges) = (Vec::new(), Vec::new(), Vec::new());
	let mut base = 0u32;
	for m in meshes {
		// Ordered by key without the shrub material bits (then the full key): keys without them keep their order.
		let mut by_tex: BTreeMap<(u32, u32), Vec<u32>> = BTreeMap::new();
		for &(key, f) in &m.faces {
			let bare = if crate::shrubs::key_k(key).is_some() { key & !crate::shrubs::MATERIAL_BITS } else { key & !(3 << crate::shrubs::WRAP_SHIFT) };
			by_tex.entry((bare, key)).or_default().extend(f.map(|i| i + base));
		}
		let first = draws.len();
		for ((_, key), idx) in by_tex {
			draws.push((key, indices.len() as u32, idx.len() as u32));
			indices.extend(idx);
		}
		let n = m.positions.len();
		ranges.push((first..draws.len(), base as usize..base as usize + n));
		base += n as u32;
	}
	(indices, draws, ranges)
}

/// The alpha carrier of a faded shrub mesh or a billboard in the vertex colour alpha: -2 - a / 256 (a 1..=0x80), decoded by the
/// shrub fragment entries; every value stays below the -1.5 baked-colour tag.
pub(super) fn shrub_carrier(a: u8) -> f32 {
	-2.0 - a as f32 / 256.0
}

/// Mip state of the terrain textures of a tfrag batch: the authored chains by texture index and the material records of
/// each mesh of the batch (by mesh index), which give the draw its K.
pub(in crate::viewer) struct TerrainRule<'a> {
	pub(super) chains: &'a [Option<Vec<Texture>>],
	pub(super) materials: Vec<&'a [terrain::TfragMaterial]>,
}

/// A tfrag mesh copy whose face keys carry the material record index in bits 8..16 next to the texture index.
pub(super) fn terrain_face_keys(m: &Mesh, mats: &[u8]) -> Mesh {
	let mut m = m.clone();
	for (f, &mat) in m.faces.iter_mut().zip(mats) {
		f.0 |= (mat as u32) << 8;
	}
	m
}

/// The first-instance word of a tfrag draw: the raw 12-bit K (signed, 1/16 mip) and the top mip level in bits 12..14.
pub(super) fn terrain_inst(k: f32, mxl: usize) -> u32 {
	((mxl.min(3) as u32) << 12) | ((k * 16.0) as i32 as u32 & 0xfff)
}

/// [PC] The device-side handles the scene build needs (wgpu handles are cheap clones and Send + Sync), so `build_scene` can run on a
/// background thread (the level prefetch) while the viewer keeps drawing the level that is still playing.
pub struct SceneCtx {
	/// Local material selection belongs to this prepared scene, independently of the visible one.
	pub studio_level: std::cell::Cell<usize>,
	pub device: wgpu::Device,
	pub queue: GatedQueue,
	pub sampler: wgpu::Sampler,
	pub wrap_samplers: [wgpu::Sampler; 3],
	pub tex_layout: wgpu::BindGroupLayout,
	/// While `build_scene` runs: the texture view of every bind group `upload` / `upload_chain` made with the scene sampler (bindless.rs).
	pub tex_log: std::cell::RefCell<Option<HashMap<wgpu::BindGroup, wgpu::TextureView>>>,
	/// A single speculative prop pass only. Match by actual binding, never by key or order.
	pub(super) prop_alpha: std::cell::RefCell<Option<HashMap<wgpu::BindGroup, (u8, u8)>>>,
	/// [PC] texture packs (repl_upload.rs): the level's replacements while `build_scene` runs, and the slots still waiting for theirs.
	pub repl: std::cell::RefCell<Option<std::sync::Arc<crate::texpack::repl::LevelRepl>>>,
	pub repl_pending: std::cell::RefCell<Vec<super::repl_upload::PendRaw>>,
	/// What this scene build may still bind of the Ready replacements (`repl_upload::BuildCap`, set by `repl_begin`).
	pub repl_cap: std::cell::Cell<super::repl_upload::BuildCap>,
	/// [PC] split view with a pack (split_orig.rs): (replacement bind group, the original's) of every slot uploaded with its replacement, and whether this build keeps them.
	pub repl_origs: std::cell::RefCell<Vec<(wgpu::BindGroup, wgpu::BindGroup)>>,
	pub orig_on: std::cell::Cell<bool>,
	/// Split view: the originals of textures a load hook replaced in the CPU tables (the sky shells), by scene texture key (`extra_hd::take_extra_originals`).
	pub extra_origs: std::cell::RefCell<HashMap<u32, Texture>>,
	/// The bindless array layout (None: per-draw bind groups).
	pub bindless_layout: Option<wgpu::BindGroupLayout>,
	/// [P89] What the light data of a level binds of the water (`prepare_studio`).
	pub(in crate::viewer) charts: Option<(wgpu::TextureView, wgpu::Sampler)>,
	/// Set on the level-prefetch thread: big buffer writes go in 4 MB pieces (see `wb`).
	pub paced: bool,
}

/// [P89] A level's light data, made on the loader (`SceneCtx::prepare_studio`) and taken over by `Gpu::studio_select`.
pub struct ReadyStudio {
	pub(in crate::viewer) level: usize,
	pub(in crate::viewer) chunk: usize,
	pub(in crate::viewer) data: crate::viewer::studio::Bindings,
}
/// The level whose light data is in the renderer, + 1 (0 = none).
pub(in crate::viewer) static STUDIO_IN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl SceneCtx {
	/// [P89] About 2 s that stood on the window's thread, with a still loading page. None: `studio_select` does it as before.
	pub fn prepare_studio(&self, level: usize, textures: &HashMap<u32, Texture>, scene: &Scene) -> Option<ReadyStudio> {
		// [062 TRAVEL] Made while the game was still on its way (studio_ahead.rs).
		let chunk = scene.p5.as_ref().map_or(0, |p| p.chunk);
		let same = crate::viewer::studio::preset(level, textures).is_some();
		if let Some(r) = super::studio_ahead::take(&self.device, level, chunk, same) { return Some(r); }
		// The old level's data must have left: two of them do not fit on small cards.
		if crate::devtune::f32("studio_loader", 1.) < 0.5 || STUDIO_IN.load(std::sync::atomic::Ordering::Acquire) != 0 {
			return None;
		}
		let preset = crate::viewer::studio::preset(level, textures)?;
		let t = std::time::Instant::now();
		let charts = self.charts.as_ref().map(|(v, s)| (v, s));
		let data = crate::viewer::metalpipe::with_stand_ins(|| crate::viewer::studio::Bindings::safe(&self.device, self.queue.sync(), Some(preset), chunk, charts));
		eprintln!("studio: level {level} made on the loader in {} ms", t.elapsed().as_millis());
		Some(ReadyStudio { level, chunk, data })
	}
}

/// The authored mip chains of the level's moby textures by texture key, registered by the level loader next to `all_textures`
/// (`Level::mip_chains`; the same 16-byte table entry layout as terrain, ties and shrubs).
static MOBY_CHAINS: std::sync::Mutex<Option<std::sync::Arc<HashMap<u32, Vec<Texture>>>>> = std::sync::Mutex::new(None);

pub fn register_moby_chains(chains: HashMap<u32, Vec<Texture>>) {
	*MOBY_CHAINS.lock().unwrap() = Some(std::sync::Arc::new(chains));
}

/// Mip chains a game pack reads at run time (R&C2: the levels of a GS texture its RAM classes sample, gsfull::texreq_mips), by texture
/// key (`KEY_MASK`; level 0 first). A key with one draws like a moby texture: its face keys' TEX1 K code picks the level as the GS does.
static RUNTIME_CHAINS: std::sync::Mutex<Option<HashMap<u32, std::sync::Arc<Vec<Texture>>>>> = std::sync::Mutex::new(None);

/// Sets (Some, level 0 first, at least 2 levels) or removes (None) the run-time chain of texture key `key`; `None` for every key
/// (`key` = u32::MAX) forgets them all (a new level).
pub fn register_runtime_chain(key: u32, chain: Option<Vec<Texture>>) {
	let mut g = RUNTIME_CHAINS.lock().unwrap();
	match chain.filter(|c| c.len() > 1) {
		_ if key == u32::MAX => *g = None,
		Some(mut c) => {
			c.truncate(4); // the slot word carries the top level in 2 bits (`moby_word`)
			g.get_or_insert_with(HashMap::new).insert(key & crate::mobies::KEY_MASK, std::sync::Arc::new(c));
		}
		None => {
			if let Some(m) = g.as_mut() {
				m.remove(&(key & crate::mobies::KEY_MASK));
			}
		}
	}
}

/// Snapshot the handles before comparing any pixels.
pub fn runtime_matches(key: u32, base: &Texture, lower: &[Texture]) -> bool {
    let old = RUNTIME_CHAINS.lock().unwrap().as_ref().and_then(|m| m.get(&(key & crate::mobies::KEY_MASK)).cloned());
    let Some(old) = old else { return lower.is_empty() };
    old.len() == 1 + lower.len().min(3) && old.iter().zip(std::iter::once(base).chain(lower))
        .all(|(a, b)| a.w == b.w && a.h == b.h && a.rgba == b.rgba)
}

/// A moved texture must sample the same pixels at every distance.
pub fn same_runtime_levels(a: u32, b: u32) -> bool {
	let Ok(chains) = RUNTIME_CHAINS.lock() else { return false };
	let Some(m) = chains.as_ref() else { return true };
	match (m.get(&a), m.get(&b)) {
		(None, None) => true,
		(Some(x), Some(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| p.w == q.w && p.h == q.h && p.rgba == q.rgba),
		_ => false,
	}
}

/// Does face key `key` draw with a moby texture's TEX1 K level choice (the moby key group, or a key with a run-time chain)?
pub(super) fn k_slot(key: u32) -> bool {
	(key & crate::mobies::KEY_MASK) >> 16 == 1 || RUNTIME_CHAINS.lock().unwrap().as_ref().is_some_and(|m| m.contains_key(&(key & crate::mobies::KEY_MASK)))
}

/// The authored chain of a moby draw slot (key with a TEX1 K code), only when its level 0 is exactly the texture the draw uses
/// (the warp actors' texture keys 0..2 are other textures than the level's); a run-time chain (`register_runtime_chain`) first.
pub(super) fn moby_chain(slot_key: u32, t: Option<&Texture>) -> Option<std::sync::Arc<Vec<Texture>>> {
	let t = t?;
	if crate::mobies::key_k(slot_key).is_none() || !k_slot(slot_key) {
		return None;
	}
	let run = RUNTIME_CHAINS.lock().unwrap().as_ref().and_then(|m| m.get(&(slot_key & crate::mobies::KEY_MASK)).cloned());
	if let Some(c) = run {
		return c.first().filter(|c| c.w == t.w && c.h == t.h && c.rgba == t.rgba).map(|_| c.clone());
	}
	let all = MOBY_CHAINS.lock().unwrap().clone()?;
	let chain = all.get(&(slot_key & crate::mobies::KEY_MASK))?;
	chain.first().filter(|c| c.w == t.w && c.h == t.h && c.rgba == t.rgba)?;
	Some(std::sync::Arc::new(chain.iter().map(|m| Texture { w: m.w, h: m.h, rgba: m.rgba.clone() }).collect()))
}

/// The first-instance word of a moby draw slot (`vs` / `vs_props` `moby_kmx`): TEX1 K (bits 2..14) and the top level of the
/// authored chain (bits 14..16); 0 when the material has no K or its texture no authored chain (plain sample).
pub(super) fn moby_word(slot_key: u32, t: Option<&Texture>) -> u32 {
	moby_word_for(slot_key, moby_chain(slot_key, t).as_deref())
}

/// `moby_word` with the slot's chain (`moby_chain`) already found.
pub(super) fn moby_word_for(slot_key: u32, chain: Option<&Vec<Texture>>) -> u32 {
	match (crate::mobies::key_k(slot_key), chain) {
		(Some(k), Some(chain)) => (k & 0xfff) << 2 | (chain.len() as u32 - 1) << 14 | if run_chain(slot_key) { GS_LEVELS } else { 0 },
		_ => 0,
	}
}

/// Slot word bit 31: the slot's texture has a run-time chain (a game pack's GS texture, R&C2). Its level 0 can hold another
/// texture's texels while the GS samples only the levels it needs (gsfull::texreq_mips), so even Lighting Enhanced's plain sample
/// (pass_world `moby_inst`) keeps the GS level choice for it. Never reaches the shader (`moby_inst` clears it).
pub(in crate::viewer) const GS_LEVELS: u32 = 1 << 31;

/// Does the texture of face key `slot_key` have a run-time chain (`register_runtime_chain`)?
fn run_chain(slot_key: u32) -> bool {
	RUNTIME_CHAINS.lock().unwrap().as_ref().is_some_and(|m| m.contains_key(&(slot_key & crate::mobies::KEY_MASK)))
}

thread_local! {
	/// [PC] Set on a scene builder thread of R&C2 (`pace_texture_uploads`): bytes of texture data written since the last pause.
	static TEX_PACE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// [PC] This thread's texture uploads (`upload`, `upload_chain`) pause 1 ms after every 2 MB, as `SceneCtx::wb` does for buffers: wgpu
/// copies a texture write into staging memory under the queue's lock, so a level's thousands of uploads in a row stall the render thread's
/// submit for 100+ ms. Pixels, order and result are unchanged. R&C1's prefetch does not call this.
pub fn pace_texture_uploads() {
	TEX_PACE.with(|c| c.set(Some(0)));
}

fn tex_pace(bytes: usize) {
	TEX_PACE.with(|c| {
		if let Some(acc) = c.get() {
			let acc = acc + bytes;
			if acc >= 2 << 20 {
				std::thread::sleep(std::time::Duration::from_millis(1));
				c.set(Some(0));
			} else {
				c.set(Some(acc));
			}
		}
	});
}

impl SceneCtx {
	/// `queue.write_buffer`, but on the level-prefetch thread (`paced`) in 4 MB pieces with a 1 ms pause after each:
	/// wgpu copies a write into its staging memory while holding the queue's pending-writes lock, so one 100 MB
	/// write would stall the main thread's acquire/submit for 100+ ms. Same bytes, same buffer, same order.
	pub(super) fn wb(&self, buf: &wgpu::Buffer, off: u64, data: &[u8]) {
		const CHUNK: usize = 4 << 20;
		let data = super::buffer_fit::clamp_write(buf.size(), off, data); // a buffer cut to the device limit takes the part that fits
		if !self.paced || data.len() <= CHUNK {
			self.queue.write_buffer(buf, off, data);
			return;
		}
		for (k, c) in data.chunks(CHUNK).enumerate() {
			self.queue.write_buffer(buf, off + (k * CHUNK) as u64, c);
			std::thread::sleep(std::time::Duration::from_millis(1));
		}
	}

	#[track_caller]
	pub(in crate::viewer) fn upload_texture(&self, t: Option<&Texture>) -> wgpu::BindGroup {
		self.upload(t, &self.sampler)
	}

	#[track_caller]
	pub(in crate::viewer) fn upload(&self, t: Option<&Texture>, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
		self.upload_mips(t, sampler, None)
	}

	/// `upload` with the smaller levels (`mip_chain`) already made.
	#[track_caller]
	pub(in crate::viewer) fn upload_mips(&self, t: Option<&Texture>, sampler: &wgpu::Sampler, mips: Option<&super::slot_pixels::Mips>) -> wgpu::BindGroup {
		let fallback = Texture { w: 1, h: 1, rgba: vec![[200, 0, 200, 255]] };
		let t = t.unwrap_or(&fallback);
		let size = wgpu::Extent3d { width: t.w as u32, height: t.h as u32, depth_or_array_layers: 1 };
		// Mipmaps for the scene sampler only (HUD art is drawn near 1:1 with `nearest`).
		let made;
        let mips = if *sampler != self.sampler { &[][..] } else if let Some(m) = mips { m.as_slice() } else {
            made = mip_chain(t);
            made.as_slice()
        };
		let site = std::panic::Location::caller();
		let file = site.file().rsplit(['/', '\\']).next().unwrap_or("scene");
		let label = match file {
			"pack_feed.rs" | "refresh.rs" => "runtime material slots".into(),
			"props_layout.rs" => "actor materials".into(),
			"residency.rs" => "P5 colour".into(),
			"hud_art.rs" => "HUD art".into(),
			"layer_fx.rs" => "live effect layers".into(),
			"metal.rs" => "metal reflections".into(),
			"scene_build.rs" => format!("scene materials at {file}:{}", site.line()),
			_ => format!("RGBA8 {file}:{}", site.line()),
		};
		let (bind, view) = Self::rgba(&self.device, &self.queue, &self.tex_layout, sampler, t, size, mips, &label);
		// bindless.rs: `load_scene` collects the views of the scene's slots (any sampler: the array shader picks the shrub wrap
		// sampler itself; a missing view turned the array path off on levels with clamped shrub materials).
		if let Some(log) = self.tex_log.borrow_mut().as_mut() {
			log.insert(bind.clone(), view);
		}
		bind
	}

	pub(super) fn rgba(device: &wgpu::Device, queue: &GatedQueue, layout: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler, t: &Texture, size: wgpu::Extent3d, mips: impl AsRef<[(u32, u32, Vec<[u8; 4]>)]>, label: &str) -> (wgpu::BindGroup, wgpu::TextureView) {
		let mips = mips.as_ref();
		let tex = device.create_texture(&wgpu::TextureDescriptor {
			label: Some(label),
			size,
			mip_level_count: 1 + mips.len() as u32,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: wgpu::TextureFormat::Rgba8Unorm,
			usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
			view_formats: &[],
		});
		queue.write_texture(
			tex.as_image_copy(),
			bytemuck::cast_slice(&t.rgba),
			wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(t.w as u32 * 4), rows_per_image: Some(t.h as u32) },
			size,
		);
		for (i, (w, h, px)) in mips.iter().enumerate() {
			queue.write_texture(
				wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: i as u32 + 1, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
				bytemuck::cast_slice(px),
				wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(*h) },
				wgpu::Extent3d { width: *w, height: *h, depth_or_array_layers: 1 },
			);
		}
		tex_pace(t.rgba.len() * 4 * 4 / 3);
		let view = tex.create_view(&Default::default());
		let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: None,
			layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
			],
		});
		(bind, view)
	}

	/// Faces grouped by texture (sorted by key), or in mesh order when `ordered` (sky shells blend in
	/// sequence). `colours` gives per-mesh vertex colours; otherwise white.
	#[track_caller]
	pub(in crate::viewer) fn batch(&self, meshes: &[&Mesh], colours: Option<&[Vec<[f32; 4]>]>, ordered: bool, textures: &HashMap<u32, Texture>, bind: &mut Vec<wgpu::BindGroup>, slots: &mut HashMap<u32, usize>) -> (Batch, [f32; 3], [f32; 3], Vec<Vertex>) {
		self.batch_spare(meshes, colours, ordered, textures, bind, slots, (0, 0))
	}

	/// `batch` with buffers `spare` (vertices, indices) larger than the data: the prop slots append grown retail pools
	/// there (`append_props`).
	#[track_caller]
	pub(super) fn batch_spare(&self, meshes: &[&Mesh], colours: Option<&[Vec<[f32; 4]>]>, ordered: bool, textures: &HashMap<u32, Texture>, bind: &mut Vec<wgpu::BindGroup>, slots: &mut HashMap<u32, usize>, spare: (usize, usize)) -> (Batch, [f32; 3], [f32; 3], Vec<Vertex>) {
		self.batch_data(meshes, colours, ordered, textures, bind, slots, spare, None)
	}

	#[track_caller]
	pub(super) fn batch_data(&self, meshes: &[&Mesh], colours: Option<&[Vec<[f32; 4]>]>, ordered: bool, textures: &HashMap<u32, Texture>, bind: &mut Vec<wgpu::BindGroup>, slots: &mut HashMap<u32, usize>, spare: (usize, usize), world: Option<&mut Option<Vec<u32>>>) -> (Batch, [f32; 3], [f32; 3], Vec<Vertex>) {
		// [PC] perf: the props batch (`spare` > 0) is returned as `Scene::props_model`, which `append_props` extends: room
		// for a quarter more vertices, so a pool growth (a respawn adds ~15 %) appends in place instead of copying the whole array
		// (130 MB, ~20 ms on the render thread). The room is address space until it is written.
		let mut verts: Vec<Vertex> = Vec::with_capacity(if spare.0 > 0 { meshes.iter().map(|m| m.positions.len()).sum::<usize>() * 5 / 4 } else { 0 });
		let mut runs: Vec<(u32, Vec<u32>)> = Vec::new();
		let mut by_tex: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
		let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
		// ARI-4: an ordered run never spans two meshes (the sky sprites draw between shells 1 and 2).
		let mut run_mesh = usize::MAX;
		for (mi, m) in meshes.iter().enumerate() {
			let base = verts.len() as u32;
			push_mesh_vertices(m, mi, colours, &mut verts, &mut lo, &mut hi);
			for &(tex, f) in &m.faces {
				let f = f.map(|i| i + base);
				if !ordered {
					by_tex.entry(tex).or_default().extend(f);
				} else if let Some(r) = runs.last_mut().filter(|r| r.0 == tex && run_mesh == mi) {
					r.1.extend(f);
				} else {
					runs.push((tex, f.to_vec()));
					run_mesh = mi;
				}
			}
		}
		if spare.0 > 0 { crate::loadlog::say(|| "bs: verts+groups".into()); }
		if !ordered {
			runs = by_tex.into_iter().collect();
		}
		let mut indices = Vec::new();
		let mut draws = Vec::new();
		for (tex, idx) in runs {
			let cull = ((tex >> 24) & 3) as u8;
			// Key bits 26..28 are the CLAMP wrap of the draw (`mobies::SLOT_MASK`): the slot's sampler clamps u, v or both.
			let wrap = (tex >> crate::shrubs::WRAP_SHIFT) & 3;
			let moby = k_slot(tex);
			let kcode = if moby { tex >> crate::mobies::K_CODE_SHIFT } else { 0 };
			let slot_key = tex & (crate::mobies::KEY_MASK | 3 << crate::shrubs::WRAP_SHIFT) | kcode << crate::mobies::K_CODE_SHIFT;
			let tex = tex & crate::mobies::KEY_MASK;
			let texture = match slots.get(&slot_key) {
				Some(&i) => i,
				None => {
					// A moby material with a TEX1 K reads the authored mip chain of its texture at the level the GS picks (`moby_word`).
					let chain = moby_chain(slot_key, textures.get(&tex)).filter(|_| kcode != 0);
					bind.push(self.upload_slot(tex, textures.get(&tex), chain.as_ref().map(|c| c.as_slice()), wrap, !ordered)); // [PC] texture packs
					slots.insert(slot_key, bind.len() - 1);
					bind.len() - 1
				}
			};
			draws.push(Draw { inst: 0, cull, texture, start: indices.len() as u32, count: idx.len() as u32 });
			indices.extend(idx);
		}
		if spare.0 > 0 { crate::loadlog::say(|| "bs: draws+indices".into()); }
		let names = if world.is_some() { ("world vertices", "world indices") }
			else if spare.0 > 0 { ("actor vertices", "actor indices") }
			else { ("vertices", "indices") };
		let packed = world.and_then(|out| super::world_vertices::pack(self.studio_level.get(), &verts, &mut indices, out));
		let upload = packed.as_deref().unwrap_or(&verts);
		let vbuf = sized_buffer(&self.device, names.0, (upload.len() + spare.0) * std::mem::size_of::<Vertex>(), wgpu::BufferUsages::VERTEX);
		self.wb(&vbuf, 0, bytemuck::cast_slice(upload));
		if spare.0 > 0 { crate::loadlog::say(|| format!("bs: vbuf written ({} verts)", verts.len())); }
		let ibuf = sized_buffer(&self.device, names.1, (indices.len() + spare.1) * 4, wgpu::BufferUsages::INDEX);
		self.wb(&ibuf, 0, bytemuck::cast_slice(&indices));
		(Batch { vbuf, ibuf, draws }, lo, hi, verts)
	}

	/// A texture with its own mip chain (level 0 first, each level half the size of the previous): no resampling, the levels are
	/// exactly the ones given (REN-CULL-SHRUB-BB-MIP, the GS reads authored levels).
	pub(in crate::viewer) fn upload_chain(&self, chain: &[Texture], sampler: &wgpu::Sampler) -> wgpu::BindGroup {
		let t = &chain[0];
		let tex = self.device.create_texture(&wgpu::TextureDescriptor {
			label: Some("of-level authored mip chains"),
			size: wgpu::Extent3d { width: t.w as u32, height: t.h as u32, depth_or_array_layers: 1 },
			mip_level_count: chain.len() as u32,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: wgpu::TextureFormat::Rgba8Unorm,
			usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
			view_formats: &[],
		});
		for (k, m) in chain.iter().enumerate() {
			self.queue.write_texture(
				wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: k as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
				bytemuck::cast_slice(&m.rgba),
				wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(m.w as u32 * 4), rows_per_image: Some(m.h as u32) },
				wgpu::Extent3d { width: m.w as u32, height: m.h as u32, depth_or_array_layers: 1 },
			);
		}
		tex_pace(chain.iter().map(|m| m.rgba.len() * 4).sum());
		let view = tex.create_view(&Default::default());
		let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: None,
			layout: &self.tex_layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
			],
		});
		// bindless.rs: `load_scene` collects the views of the scene's slots (any sampler: the array shader picks the shrub wrap
		// sampler itself; a missing view turned the array path off on levels with clamped shrub materials).
		if let Some(log) = self.tex_log.borrow_mut().as_mut() {
			log.insert(bind.clone(), view);
		}
		bind
	}

	/// The instance-aware builder (BRIDGE-29, shared with the shrub batch of BRIDGE-27): like `batch` over unordered world
	/// meshes, but every mesh keeps its own draws, one per (mesh, texture) in ascending texture key, in mesh order. Returns
	/// the batch (its `draws` are that static list), the bounds, the vertices as uploaded, and per mesh its range in
	/// `draws` and its vertex range.
	#[track_caller]
	pub(in crate::viewer) fn batch_instances(&self, meshes: &[&Mesh], textures: &HashMap<u32, Texture>, bind: &mut Vec<wgpu::BindGroup>, slots: &mut HashMap<u32, usize>, terrain: Option<&TerrainRule>, shrub_chains: &[Option<Vec<Texture>>], mut alpha: Option<&mut crate::viewer::tie_alpha::Slots>, extra: wgpu::BufferUsages, ties: bool) -> (Batch, [f32; 3], [f32; 3], Vec<Vertex>, Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>) {
		let mut verts: Vec<Vertex> = Vec::new();
		let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
		// [PC] buffer_fit.rs: a batch over the device's buffer limit keeps the leading meshes that fit (the others get empty ranges).
		let all = meshes.len();
		let counts: Vec<(usize, usize)> = meshes.iter().map(|m| (m.positions.len(), m.faces.len() * 3)).collect();
		let keep = super::buffer_fit::fit_prefix(&counts, std::mem::size_of::<Vertex>() as u64, self.device.limits().max_buffer_size);
		if keep < all { eprintln!("gpu: instance batch of {all} meshes ({} vertices) is over the device buffer limit: the first {keep} meshes are kept", counts.iter().map(|c| c.0).sum::<usize>()); }
		let meshes = &meshes[..keep];
		for (mi, m) in meshes.iter().enumerate() {
			push_mesh_vertices(m, mi, None, &mut verts, &mut lo, &mut hi);
		}
		let (indices, runs, mut ranges) = instance_layout(meshes);
		ranges.resize(all, (ranges.last().map_or(0, |r| r.0.end)..ranges.last().map_or(0, |r| r.0.end), verts.len()..verts.len()));
		let mut draws = Vec::new();
		for (mi, (dr, _)) in ranges.iter().enumerate() {
			for &(key, start, count) in &runs[dr.clone()] {
				let cull = ((key >> 24) & 3) as u8;
				let mut wrap = (key >> crate::shrubs::WRAP_SHIFT) & 3;
				let shrub_k = crate::shrubs::key_k(key);
				let key = crate::shrubs::bare_key(key);
				// A terrain face key is its texture index, with the material record index in bits 8..16 (`terrain_face_keys`).
				let (key, inst, chain) = match terrain {
					Some(t) => {
						let (tex, mat) = (key & 0xff, (key >> 8) & 0xff);
						let chain = t.chains.get(tex as usize).and_then(|c| c.as_ref());
						let material = t.materials[mi].get(mat as usize);
						let inst = material.map_or(0, |m| terrain_inst(m.k, chain.map_or(0, |c| c.len() - 1)));
						// The record's GS CLAMP_1 (REPEAT or CLAMP per axis): a REPEAT v at a fading cliff edge drew the top row of the
						// texture as a thin line there (Eudora cliff undersides, our notes run 21).
						wrap = material.map_or(0, |m| m.wrap);
						(tex, inst, chain)
					}
					// A shrub mesh draw's first instance is its material word (`vs_shrub`): CLAMP wrap, TEX1 K and the top level of
					// its texture's authored chain (MXL = mips - 1); its slot has the wrap's sampler.
					None => match shrub_k {
						Some(k) => {
							let chain = shrub_chains.get((key & 0xff) as usize).and_then(|c| c.as_ref());
							// A tie (key group 2) without an authored chain keeps the plain sample (word = the wrap alone, `tie_kmx`).
							let word = if chain.is_none() && (key >> 16) == 2 { wrap } else { wrap | k << 2 | (chain.map_or(0, |c| c.len() as u32 - 1)) << 14 };
							(key, word, chain)
						}
						None => (key, wrap, None),
					},
				};
				let slot_key = key | wrap << crate::shrubs::WRAP_SHIFT;
				let texture = match slots.get(&slot_key) {
					Some(&i) => i,
					None => {
						if let Some(a) = alpha.as_deref_mut() {
							a.record(bind.len(), textures.get(&key), chain.map(|c| c.as_slice()));
						}
						bind.push(self.upload_slot(key, textures.get(&key), chain.map(|c| c.as_slice()), wrap, true)); // [PC] texture packs
						slots.insert(slot_key, bind.len() - 1);
						bind.len() - 1
					}
				};
				draws.push(Draw { inst, cull, texture, start, count });
			}
		}
		if crate::loadlog::on() { crate::loadlog::say(|| format!("gpu: instance batch {} meshes, {} vertices ({} MB), {} indices, max {} per mesh", all, verts.len(), verts.len() * std::mem::size_of::<Vertex>() >> 20, indices.len(), counts.iter().map(|c| c.0).max().unwrap_or(0))); }
		let names = if ties { ("tie vertices", "tie indices") }
			else if terrain.is_some() { ("terrain LOD vertices", "terrain LOD indices") }
			else { ("shrub vertices", "shrub indices") };
		let vbuf = buffer(&self.device, names.0, bytemuck::cast_slice(&verts), wgpu::BufferUsages::VERTEX | extra);
		// The tie batch writes all vertices after copying the near LOD's light.
		if !ties || crate::devtune::f32("vram_tie_write", 0.) <= 0.5 {
			self.wb(&vbuf, 0, bytemuck::cast_slice(&verts));
		}
		let ibuf = buffer(&self.device, names.1, bytemuck::cast_slice(&indices), wgpu::BufferUsages::INDEX);
		self.wb(&ibuf, 0, bytemuck::cast_slice(&indices));
		(Batch { vbuf, ibuf, draws }, lo, hi, verts, ranges)
	}
}

#[test]
fn refresh_checks_lower_levels_and_shape() {
    let key = 0x1_ffab;
    let image = |a| Texture { w: 1, h: 1, rgba: vec![[a; 4]] };
    register_runtime_chain(key, Some(vec![image(4), image(6)]));
    assert!(runtime_matches(key, &image(4), &[image(6)]));
    assert!(!runtime_matches(key, &image(4), &[image(7)]));
    assert!(!runtime_matches(key, &image(4), &[]));
    register_runtime_chain(key, None);
    assert!(runtime_matches(key, &image(4), &[]));
}

