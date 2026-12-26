//! Compact 3D incident radiance, a sparse light index and a mipmapped surface library.
//! These bindings are shared by the main view and the mirrored view of the same scene.
#[path = "sprite_pages.rs"]
mod sprite_pages;
use wgpu::util::DeviceExt;
use wgpu::{BindGroupLayoutEntry as Entry, BindingType as B, ShaderStages as St, TextureViewDimension as View};

const fn image(binding: u32, view_dimension: View) -> Entry {
	Entry {
		binding,
		visibility: St::FRAGMENT,
		count: None,
		ty: B::Texture {
			sample_type: wgpu::TextureSampleType::Float { filterable: true },
			view_dimension,
			multisampled: false,
		},
	}
}
pub(in crate::viewer) const LAYOUT: [Entry; 4] = [
	image(12, View::D3),
	Entry {
		binding: 13,
		visibility: St::FRAGMENT,
		count: None,
		ty: B::Buffer {
			ty: wgpu::BufferBindingType::Storage { read_only: true },
			has_dynamic_offset: false,
			min_binding_size: None,
		},
	},
	image(14, View::D2Array),
	image(17, View::D2Array),
];

pub(in crate::viewer) struct Bindings {
	pub chunk: usize,
	pub level: Option<usize>,
	pub view: Option<[f32;3]>,
	pub lighting: super::illumination::Lighting,
	pub family: u32,
	pub room_tag: Option<u32>,
	pub grade: u32,
	pub trace: Option<super::trace::Trace>,
    #[cfg(feature="scene-winner")]
    pub winner:Option<super::winner::Stage>,
	pub volume: wgpu::TextureView,
	pub lights: wgpu::Buffer,
    pub probe28:Option<wgpu::Buffer>,
	pub materials: wgpu::TextureView,
	pub plates: wgpu::TextureView,
}

fn blob(art: Option<&super::Preset>, file: &str, limit: u64) -> Option<Vec<u8>> {
	let base = &art?.dir;
	let path = if file == "plates.bin" {
		super::profile()?.dir.join(file)
	} else {
		base.join(file)
	};
	let size = crate::slim::size(&path).ok()?;
	if size > limit {
		crate::refused::note(&path, &format!("{size} bytes, the limit is {limit}"));
		return None;
	}
	crate::refused::check(&path, crate::slim::read(&path).ok(), "cannot be read")
}
fn volume_header(b: &[u8], volume: bool) -> Option<([u32; 4], &[u8])> {
	let (header, data) = b.split_at_checked(16)?;
	let [w, h, d, m] = std::array::from_fn(|i| u32::from_le_bytes(header[i * 4..i * 4 + 4].try_into().unwrap()));
	if w == 0 || h == 0 || d == 0 || w > 2048 || h > 2048 || d > if volume { 1024 } else { 2048 } || m == 0 || m > 1 + w.max(h).ilog2() {
		return None;
	}
	let len: usize = (0..m)
		.map(|k| {
			let planes = if volume { (d >> k).max(1) } else { d };
			(w >> k).max(1) as usize * (h >> k).max(1) as usize * planes as usize * 4
		})
		.sum();
	(len == data.len()).then_some(([w, h, d, m], data))
}
/// A picture file ready for the card and its check number.
pub(super) fn fetch(art: Option<&super::Preset>, file: &str, volume: bool) -> super::early::Atlas {
	// [P83] The scenery packets' own surfaces.bin (up to 344 layers, 460 MB) may lie in the map folder: before, 256 layers and 384 MB were the end and
	// such a map silently got one grey texel.
	let mut bytes = blob(art, file, 768 << 20).unwrap_or_default();
	// [P88 MEMORY] The packet's own copies of the light volume and the plates are not uploaded again when they are the same (winner.rs `shared`).
	// Taken before the sprite pages are added: those lie behind the plates and move none of them.
	#[cfg(feature="scene-winner")]
	let crc = (super::winner::requested() && crate::devtune::f32("r10_atlases", 1.) > 0.5 && file != "surfaces.bin" && bytes.len() > 16)
		.then(|| crc32fast::hash(&bytes));
	#[cfg(not(feature="scene-winner"))]
	let crc = None;
	if file == "plates.bin" && !volume {
		if let Some(profile) = super::profile() {
			sprite_pages::append(&mut bytes, &profile.dir);
		}
	}
	(bytes, crc)
}
/// The lights of a map; None = no such file or not usable.
pub(super) fn lights(art: Option<&super::Preset>) -> Option<Vec<u8>> {
	blob(art, "lights.bin", 96 << 20)
		.filter(|b| b.len() >= 64 && b.len() % 16 == 0 || { if let Some(a) = art { crate::refused::note(&a.dir.join("lights.bin"), "wrong length") }; false })
}
fn atlas(device: &wgpu::Device, queue: &wgpu::Queue, art: Option<&super::Preset>, file: &str, volume: bool) -> (wgpu::TextureView, Option<u32>) {
	let (mut bytes, crc) = Some(file).filter(|f| *f != "surfaces.bin").and_then(|f| super::early::atlas(art, f)).unwrap_or_else(|| fetch(art, file, volume));
	// The bake knows only our bodies: where the disc's own stand, the points behind ours get light. The number stays that of the file.
	if let (true, Some(a)) = (volume && bytes.len() > 16, art) && crate::viewer::own_shape::area(a.level).is_some()
		&& let (Some(l), Ok(r)) = (lights(art), crate::slim::read(a.dir.join("room.rt"))) {
		crate::viewer::own_shape::volume::fill(a.level, &l, &r, &mut bytes);
	}
	if let (true, Some(a)) = (volume, art) && crate::viewer::room_hue::any(a.level) && let Some(l) = lights(art) { crate::viewer::room_hue::volume(a.level, &l, &mut bytes); }
	let ([width, height, depth_or_array_layers, mip_level_count], data) =
		volume_header(&bytes, volume).filter(|(h, _)| volume || h[2] <= device.limits().max_texture_array_layers).unwrap_or(([1, 1, 1, 1], &[128, 128, 128, 255]));
	if let (Some(a), 1) = (art, width) {
		let place = if file == "plates.bin" { super::profile().map(|p| p.dir.join(file)) } else { Some(a.dir.join(file)) };
		if let Some(p) = place.filter(|p| crate::slim::is_file(p)) {
			crate::refused::note(&p, "wrong size, form or number of layers: one grey pixel instead");
		}
	}
	if art.is_some() {
		eprintln!("studio: {file} {width} x {height} x {depth_or_array_layers}, {mip_level_count} levels");
	}
	#[cfg(feature="scene-winner")]
	let make = |desc: &wgpu::TextureDescriptor| super::winner::in_pieces(device, queue, desc, data); // [P88 MEMORY] upload.rs
	#[cfg(not(feature="scene-winner"))]
	let make = |desc: &wgpu::TextureDescriptor| device.create_texture_with_data(queue, desc, wgpu::util::TextureDataOrder::MipMajor, data);
	let tex = make(
		&wgpu::TextureDescriptor {
			label: Some(file),
			size: wgpu::Extent3d {
				width,
				height,
				depth_or_array_layers,
			},
			mip_level_count,
			sample_count: 1,
			dimension: if volume {
				wgpu::TextureDimension::D3
			} else {
				wgpu::TextureDimension::D2
			},
			format: wgpu::TextureFormat::Rgba8Unorm,
			view_formats: &[],
			usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
		},
	);
	let crc = crc.filter(|_| width > 1 && (!volume || mip_level_count == 1));
	(tex.create_view(&wgpu::TextureViewDescriptor {
		dimension: Some(if volume { View::D3 } else { View::D2Array }),
		..Default::default()
	}), crc)
}
impl Bindings {
	/// `new`; a fault in the map's files gives the empty bindings (the map in its older light) in place of the end of the game.
	pub fn safe(device: &wgpu::Device, queue: &wgpu::Queue, art: Option<&super::Preset>, chunk: usize, charts: Option<(&wgpu::TextureView,&wgpu::Sampler)>) -> Self {
		if art.is_none() || crate::viewer::gpu_errors::strict() { return Self::new(device, queue, art, chunk, charts); }
		crate::texpack::guard::guarded_text("studio: the light data of the map has a fault, the older light is used", || Self::new(device, queue, art, chunk, charts)).unwrap_or_else(|why| {
			crate::refused::note(std::path::Path::new("the level's light data"), &format!("map {}, terrain {chunk}: {why}", art.map_or(0, |p| p.level)));
			Self::new(device, queue, None, 0, charts)
		})
	}
	pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, art: Option<&super::Preset>, chunk: usize, _charts: Option<(&wgpu::TextureView,&wgpu::Sampler)>) -> Self {
		// [P88 LOADING] Side by side (Florana 2.6 s one after another).
		let turn = crate::viewer::gpu::studio_ahead::mine();
		let ((volume,_volume_crc), (plates,_plates_crc)) = std::thread::scope(|s| {
			let a = s.spawn(|| { if let Some(a) = art { crate::viewer::gpu::studio_ahead::wait_for_shape(turn, a.level); } atlas(device, queue, art, "irradiance.bin", true) });
			let c = atlas(device, queue, art.filter(|_| super::action::enabled()), "plates.bin", false);
			(a.join().unwrap_or_else(|e| std::panic::resume_unwind(e)), c)
		});
		let mut contents = super::early::lights(art).unwrap_or_else(|| lights(art))
			.unwrap_or_else(|| vec![0; 64]);
		// Read from the same immutable vector as the shader. The room code
		// need not be the level number. Dynamic rows are appended after it.
		let room_tag = contents.get(1038*16..1038*16+4)
			.map(|b| f32::from_le_bytes(b.try_into().unwrap()))
			.filter(|v| v.is_finite() && *v>=0. && *v<65535. && v.fract()==0.)
			.map(|v| v as u32);
		super::illumination::reserve(&mut contents);
		let lights = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
			label: Some("local lights"),
			contents: &contents,
			usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
		});
        let trace=super::trace::Trace::new(device,queue,art,&contents);
        // [062 TRAVEL] Not for the empty light data of a map that is left: the next one's files are being read already.
        if art.is_some() {super::early::end();}
        #[cfg(feature="scene-winner")]
        let mut winner=super::winner::Stage::new(device,queue,art,trace.as_ref(),chunk,[(&volume,_volume_crc),(&plates,_plates_crc)],_charts);
        #[cfg(feature="scene-winner")]
        if let Some(p)=art {crate::viewer::own_shape::spent(p.level,turn!=0);}
        #[cfg(feature="scene-winner")]
        if let (Some(stage),Some(p))=(&mut winner,art){stage.configure_materials(p.level,&contents);}
        // [P88 MEMORY] One material library for both roads: the packet's is this file with its own layers added behind it (geology.rs, finish.rs).
        #[cfg(feature="scene-winner")]
        let materials=winner.as_ref().map(|w|w.library());
        #[cfg(not(feature="scene-winner"))]
        let materials=None;
        let materials=materials.unwrap_or_else(||atlas(device, queue, art, "surfaces.bin", false).0);
		Self {
			chunk, level: art.map(|p|p.level),
            probe28:super::tap28::new_buffer(device),
			view: None,
			lighting: Default::default(),
			family: art.map_or(0,|p|p.family),
			room_tag,
			grade: art.map_or(0,|p|p.grade),
			volume,
			lights,
			materials,
			plates,
			trace,
            #[cfg(feature="scene-winner")]
            winner,
		}
	}
	/// [b159 ST3-1] Another terrain chunk of the same level: these atlases, lights and the ray tracing room are the level's own; only the
	/// fast renderer has a packet per chunk. True: everything stays, with the new chunk number. False: `new` has to run.
	pub fn adopt_chunk(&mut self, chunk: usize) -> bool {
		#[cfg(feature="scene-winner")]
		if self.winner.as_mut().is_some_and(|s| s.retarget(chunk)) {
			self.chunk=chunk;
			return true;
		}
		self.chunk==chunk
	}
	/// Bindless draws keep both the texture slot and the GS wrapping bits intact.
	/// Their extra material word lives in the first 16 KiB of the per-scene table.
	pub fn slots(&self,queue: &wgpu::Queue, words: &[u32]) {
		if self.family==0 || self.lights.size()<16384 {return;}
		let mut entries=[0.0f32;4096];
		for (entry, &word) in entries.iter_mut().zip(words) {
			*entry=((word >> 20) & 2047) as f32;
		}
		queue.write_buffer(&self.lights,0,bytemuck::cast_slice(&entries));
	}
	pub fn entries(&self) -> [wgpu::BindGroupEntry<'_>; 4] {
		[
			wgpu::BindGroupEntry {
				binding: 12,
				resource: wgpu::BindingResource::TextureView(&self.volume),
			},
			wgpu::BindGroupEntry {
				binding: 13,
				resource: self.lights.as_entire_binding(),
			},
			wgpu::BindGroupEntry {
				binding: 14,
				resource: wgpu::BindingResource::TextureView(&self.materials),
			},
			wgpu::BindGroupEntry {
				binding: 17,
				resource: wgpu::BindingResource::TextureView(&self.plates),
			},
		]
	}
}
