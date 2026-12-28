//! Optional local art direction. The level loader picks the bindings by scene number AND original
//! pixel identities. The active GPU assets change only when the host installs that exact scene.
use std::{collections::HashMap, path::PathBuf, sync::OnceLock};
use rac_formats::level::Texture;
pub(in crate::viewer) mod action;
mod detail;
mod detail_key;
mod equal;
pub use equal::equal_bindings;
pub mod ahead;
pub mod body_page;
mod casting;
mod architecture;
pub(in crate::viewer) fn sweeps(art: Option<&Preset>, ties: &[rac_formats::ties::LitTie]) -> architecture::Curves {
	let active = art.is_some_and(|s|s.family!=2) && profile().and_then(|p| p.action.as_ref()).is_some_and(|p|p.flashes>0);
	let budget = if active && profile().is_some_and(|p|p.quality>=3){240_000}else{115_000};
	architecture::Curves::new(ties, if active{0.95}else{0.0}, budget)
}
mod illumination;
mod afterglow;
pub use casting::{Casting,Instance,approved};
pub use detail::{refine, equipment};
pub use detail_key::key as visual_identity;
mod garment;
mod resources;
#[cfg_attr(not(feature="scene-winner"),allow(dead_code))]
mod early;
pub(in crate::viewer) mod tap28;
pub(in crate::viewer) mod receiver;
pub(in crate::viewer) mod deferred;
mod visibility;
mod subcells;
#[cfg(feature="scene-winner")]
pub(crate) mod winner;
pub mod snapshot;
pub mod visor;
mod shader;
pub(super) mod own_lake;
mod spring;
pub mod trace;
pub use garment::Wardrobe;
pub(super) use resources::{Bindings, LAYOUT};
pub(super) use shader::{level_source, post_source, veg_source};

struct Profile {
	dir: PathBuf,
	presets: HashMap<usize, Preset>,
	quality: u32,
	action: Option<action::Palette>,
	forms: casting::Library,
}
pub(super) struct Preset {
	dir: PathBuf,
	pub(in crate::viewer) level: usize,
	family: u32,
	grade: u32,
	materials: HashMap<u64, u32>,
	match_keys: Vec<(u32, u64)>,
	/// `whole` found everything once; it is asked every frame.
	complete: std::sync::atomic::AtomicBool,
}
impl Preset {
	fn read(dir: PathBuf, level: usize, family: u32, grade: u32) -> Option<Self> {
		if family > 2 || grade > 127 { return None; }
		let mut materials = HashMap::new();
		let mut match_keys = Vec::new();
		let lut = std::fs::read_to_string(dir.join("materials.tsv")).ok()?;
		for row in lut.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
			let mut words = row.split_whitespace();
			let id = u64::from_str_radix(words.next()?, 16).ok()?;
			let kind = words.next()?.parse::<u32>().ok()?;
			let key = u32::from_str_radix(words.next()?, 16).ok()?;
			let index = words.next().unwrap_or("0").parse::<u32>().ok()?;
			if kind > 15 || index > 2047 { return None; }
			// Bits 0..15 remain the original GS word. Preserve bit 31 for run-time mip chains.
			materials.insert(id, kind << 16 | index << 20);
			if match_keys.len() < 3 { match_keys.push((key, id)); }
		}
		// [P83 INSTALL] The two small files of every map are there from the start (the shader list needs them); the large ones may come while the
		// game is already running (`whole`).
		if match_keys.len()!=3 || !crate::slim::is_file(dir.join("lights.bin")){
			return None;
		}
		Some(Self{dir,level,family,grade,materials,match_keys,complete:Default::default()})
	}
	/// [P85 FIRST START] A map of the list whose files are not there yet: enough for the shader list, never `whole` (`reload` reads it again).
	fn announced(dir: PathBuf, level: usize, family: u32, grade: u32) -> Option<Self> {
		(family <= 2 && grade <= 127 && !dir.join("materials.tsv").exists())
			.then(|| Self{dir,level,family,grade,materials:HashMap::new(),match_keys:Vec::new(),complete:Default::default()})
	}
	/// The map's large files are there too: looked at when the map is entered.
	fn whole(&self) -> bool {
		use std::sync::atomic::Ordering::Relaxed;
		if self.match_keys.is_empty() {return false;}
		if self.complete.load(Relaxed) {return true;}
		let all=["surfaces.bin","irradiance.bin"].iter().all(|n|crate::slim::is_file(self.dir.join(n)));
		self.complete.store(all,Relaxed);
		all
	}
}
fn load() -> Option<Profile> {
	let dir = PathBuf::from(std::env::var_os("RAC_STUDIO_DIR")?);
	let mut presets = HashMap::new();
	if let Ok(manifest) = std::fs::read_to_string(dir.join("maps.tsv")) {
		for line in manifest.lines() {
			let mut fields = line.split_whitespace();
			let Some(level) = fields.next().and_then(|v| v.parse::<usize>().ok()) else {continue};
			let Some(name) = fields.next() else {continue};
			if !name.bytes().all(|ch| ch.is_ascii_alphanumeric() || ch==b'_' || ch==b'-'){continue;}
			let family = fields.next().and_then(|v| v.parse().ok()).unwrap_or(1);
			let grade = fields.next().and_then(|v| v.parse().ok()).unwrap_or(2);
			let map_root = std::env::var_os("RAC_P5_MAPS").map(PathBuf::from).unwrap_or_else(||dir.clone());
			let folder=map_root.join(name);
			if let Some(p)=crate::refused::check(&folder.join("materials.tsv"),Preset::read(folder.clone(),level,family,grade).or_else(||Preset::announced(folder.clone(),level,family,grade)),"wrong form, or lights.bin beside it is missing"){presets.insert(level,p);}
		}
	} else {
		if !dir.join("level.txt").is_file() {crate::refused::look("maps.tsv","no map gets the new picture, no ray tracing, the old PS2 models everywhere");}
		let level = std::fs::read_to_string(dir.join("level.txt")).ok()?.trim().parse().ok()?;
		presets.insert(level,Preset::read(dir.clone(),level,0,1)?);
	}
	if !dir.join("scene.wgsl").is_file() {crate::refused::look("scene.wgsl","no new picture at all");}
	if presets.is_empty() || !dir.join("scene.wgsl").is_file() {return None;}
	if !dir.join("action.tsv").is_file() {crate::refused::look("action.tsv","plain effects, and other shaders than with it");}
	if !dir.join("rays.wgsl").is_file() {crate::refused::look("rays.wgsl","no ray tracing");}
	let quality = std::env::var("RAC_STUDIO_QUALITY").ok().and_then(|v|v.parse::<u32>().ok()).unwrap_or(2).min(3);
	eprintln!("studio: {} scene profiles, quality {quality} at {}", presets.len(),dir.display());
	let action=action::Palette::read(&dir);
	if action.is_some(){eprintln!("studio: high dynamic range effects and detail meshes enabled");}
	let forms=casting::Library::read(&dir,quality);
	Some(Profile{dir,presets,quality,action,forms})
}
static PROFILE: std::sync::atomic::AtomicPtr<Profile> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
static FIRST: OnceLock<()> = OnceLock::new();
fn profile() -> Option<&'static Profile> {
	FIRST.get_or_init(set_profile);
	// SAFETY: null, or a leaked box that is never freed or written again (`set_profile`).
	unsafe { PROFILE.load(std::sync::atomic::Ordering::Acquire).as_ref() }
}
fn set_profile() {
	if let Some(p) = load() {
		PROFILE.store(Box::leak(Box::new(p)), std::sync::atomic::Ordering::Release);
	}
}
/// [P84 GATE] Reads the list of maps and of the detailed bodies again: files came while the game was running. The old lists stay alive (others may
/// still hold them), a few MB for each map that came late.
pub fn reload() {
	if FIRST.get().is_some() {
		set_profile();
	}
}
pub(in crate::viewer) fn subject_z(d:&wgpu::Device)->bool {
    cfg!(feature="scene-winner") && crate::devtune::f32("studio_subject_z",0.)>0.5 &&
        profile().is_some() && trace::enabled(d) &&
        d.features().contains(wgpu::Features::SHADER_EARLY_DEPTH_TEST) &&
        std::env::var_os("RAC_SAMPLE_FIELD").is_none() && !receiver::fades()
}
/// A card for the scans, without a window.
#[cfg(feature="scene-winner")]
fn card() -> Option<&'static wgpu::Device> {
	static CARD: std::sync::OnceLock<Option<wgpu::Device>> = std::sync::OnceLock::new();
	CARD.get_or_init(|| {
		let i = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::VULKAN, ..wgpu::InstanceDescriptor::new_without_display_handle_from_env() });
		let a = pollster::block_on(i.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).ok()?;
		let f = a.features() & (wgpu::Features::TEXTURE_BINDING_ARRAY | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING | wgpu::Features::FLOAT32_FILTERABLE);
		pollster::block_on(a.request_device(&wgpu::DeviceDescriptor { required_features: f, required_limits: a.limits(), ..Default::default() })).ok().map(|x| x.0)
	}).as_ref()
}
/// The scenery of a map in world space without a window or a game (`rac3-play --solid-scan`).
pub fn bodies(level: usize, chunk: usize, ways: &crate::solid::plan::Ways) -> Option<crate::solid::Soup> {
	#[cfg(feature="scene-winner")]
	{ winner::bodies(card()?, level, chunk, ways) }
	#[cfg(not(feature="scene-winner"))]
	{ let _ = (level, chunk, ways); None }
}
/// Where the plants of a map stand over its ground, without a window or a game (`rac3-play --plant-scan`): a line a plant.
/// `disc`: name and lowest point of the disc's own piece of that number.
pub fn plants(level: usize, chunk: usize, disc: &dyn Fn(usize) -> Option<(String, f32)>) -> Option<Vec<String>> {
	#[cfg(feature="scene-winner")]
	{
		let g = |v: Option<f32>| v.map_or("-".to_owned(), |v| format!("{v:.3}"));
		Some(winner::feet(card()?, level, chunk)?.iter().map(|f| {
			let own = disc(f.piece);
			format!("{}\t{}\t{}\t{}\t{:.2} {:.2} {:.2}\t{:.2}\t{:.2}\t{}\t{}\t{}\t{:.3}\t{}\t{}", f.id, f.asset, f.mesh, f.piece, f.at[0], f.at[1], f.at[2], f.high, f.up,
				g(f.gap.map(|v| v[0])), g(f.gap.map(|v| v[1])), g(f.gap.map(|_| f.flat)), f.down, own.as_ref().map_or("-", |o| &o.0), g(own.as_ref().map(|o| f.low - o.1)))
		}).collect())
	}
	#[cfg(not(feature="scene-winner"))]
	{ let _ = (level, chunk, disc); None }
}
/// How sharp the pictures lie on the bodies of a map, without a window or a game (`rac3-play --skin-scan MAPS OUTDIR`): a line a body.
pub fn sharpness(level: usize, chunk: usize) -> Option<Vec<String>> {
	#[cfg(feature="scene-winner")]
	{ winner::sharpness(card()?, level, chunk) }
	#[cfg(not(feature="scene-winner"))]
	{ let _ = (level, chunk); None }
}
/// How much the coarser forms of a map's bodies are off where they come, without a window or a game (`rac3-play --form-scan MAPS OUTDIR`).
pub fn forms(level: usize, chunk: usize) -> Option<Vec<String>> {
	#[cfg(feature="scene-winner")]
	{ winner::forms(card()?, level, chunk) }
	#[cfg(not(feature="scene-winner"))]
	{ let _ = (level, chunk); None }
}
#[cfg(feature="scene-winner")]
pub use winner::shape_scan::Piece as DiscPiece;
/// How far our bodies leave the shape of the disc's pieces, without a window or a game (`rac3-play --shape-scan ISO MAPS OUTDIR`): a line a piece.
/// `disc`: the piece of that number, `floor`: what the player can stand on or touch.
#[cfg(feature="scene-winner")]
pub fn shapes(level: usize, chunk: usize, disc: &(dyn Fn(usize) -> Option<DiscPiece> + Sync), floor: &[[[f32; 3]; 3]]) -> Option<Vec<String>> {
	winner::shapes(card()?, level, chunk, disc, floor)
}
/// Smooth plates of ours over the disc's drawing (`rac3-play --plain-scan ISO MAPS OUTDIR`): a line for a piece's floor and one for the rest of it.
#[cfg(feature="scene-winner")]
pub fn plain(level: usize, chunk: usize, disc: &(dyn Fn(usize) -> Option<DiscPiece> + Sync), count: usize, pictures: &std::collections::HashMap<u32, rac_formats::level::Texture>, floor: &[[[f32; 3]; 3]]) -> Option<Vec<String>> {
	winner::plain(card()?, level, chunk, disc, count, pictures, floor)
}
/// `rac3-play --page-packs ROOT [OUT]`: the ready-made form of the loose pictures of all maps (winner/page_pack.rs), without a window or a game.
pub fn page_packs(root: &std::path::Path, out: Option<&std::path::Path>) -> u8 {
	#[cfg(feature="scene-winner")]
	{ winner::page_packs(root, out) }
	#[cfg(not(feature="scene-winner"))]
	{ let _ = (root, out); 2 }
}
/// [P88 LOADING] The loader begins with a map: its large packet is read beside it (winner.rs `ahead`).
pub fn read_ahead(d: &wgpu::Device, level: usize, chunk: usize) {
	#[cfg(feature="scene-winner")]
	winner::ahead(d, level, chunk);
	#[cfg(not(feature="scene-winner"))]
	let _ = (d, level, chunk);
}
/// [061] That map was left again before its scene was made: nothing of it stays in memory.
pub fn read_left(level: usize) {
	#[cfg(feature="scene-winner")]
	winner::left(level);
	#[cfg(not(feature="scene-winner"))]
	let _ = level;
}
/// The scene layers of the map have decided about the disc's own shape: nobody waits for it any longer.
pub(super) fn shape_said(level: usize) { early::said(level) }
pub fn active(level: usize) -> bool {
	profile().is_some_and(|p| p.presets.get(&level).is_some_and(Preset::whole))
}
/// The look of a level that is in the renderer already (its pictures were compared when it came in).
pub(super) fn preset_of(level: usize) -> Option<&'static Preset> {
	profile()?.presets.get(&level).filter(|p| p.whole())
}
pub(super) fn preset(level: usize, textures: &HashMap<u32, Texture>) -> Option<&'static Preset> {
	let all=profile()?;
	if level < 1000 && !all.presets.contains_key(&level) { // usize::MAX = no level yet
		crate::refused::look(&format!("maps.tsv line for map {level}"),"this map keeps its old picture");
	}
	let s=all.presets.get(&level).filter(|s|s.whole())?;
	s.match_keys.iter().all(|(k,id)|textures.get(k).is_some_and(|t|super::metalfx::texture_hash(t)==*id)).then_some(s)
}
pub(super) fn surface(t: Option<&Texture>, art: Option<&Preset>) -> u32 {
	let Some(s)=art else {return super::metalfx::texture_flag(t)};
	let Some(tex) = t else { return 0 };
	s.materials.get(&super::metalfx::texture_hash(tex)).copied().unwrap_or(0)
}
/// A late actor texture can occupy a new slot as soon as the game streams it.
/// Use the active scene's RGB registry but preserve the old material word for
/// legacy profiles and any texture the scene does not recognise.
pub(super) fn actor_surface(level:Option<usize>, t: Option<&Texture>)->u32 {
	let preset=level.and_then(|k|profile()?.presets.get(&k)).filter(|art|art.family!=0);
	surface(t,preset)
}
pub(super) fn actor_surface_rgb(level: Option<usize>, t: &Texture, id: u64) -> u32 {
    let Some(art) = level.and_then(|k| profile()?.presets.get(&k)).filter(|art| art.family != 0) else {
        return super::metalfx::texture_flag(Some(t));
    };
    art.materials.get(&id).copied().unwrap_or(0)
}

pub(super) fn floor(t: Option<&Texture>, art: Option<&Preset>) -> bool {
	let word = surface(t, art);
	match art {
		Some(p) if p.family==0 => matches!((word >> 16) & 15, 3 | 7 | 9 | 13),
		Some(_) => ((word >> 16) & 15)==3,
		None => super::metalfx::planar_material(word),
	}
}
pub(super) fn light(u: &mut super::Uniforms, anchor: [f32; 4], family: u32) {
	u.metal[13][0] = 11.0;
	u.metal[13][1] = 45.0;
	u.metal[13][2] = 0.05;
	let q=profile().map_or(0,|p|p.quality);
	u.metal[13][3] = (family+4*q) as f32;
	u.metal[14][1..].copy_from_slice(&anchor[..3]);
	u.eye[3] = -1.0 - anchor[3].rem_euclid(4096.);
}

pub(super) fn boot_rooms()->Vec<usize> {
    let Some(p)=profile() else { return Vec::new() };
    let mut rooms:Vec<_>=p.presets.values().filter_map(|a|{
        let b=crate::slim::part(a.dir.join("lights.bin"),1038*16,4).ok()?;
        let v=f32::from_le_bytes(b.try_into().ok()?);
        (v.is_finite() && v>=0. && v<65535. && v.fract()==0.).then_some(v as usize)
    }).collect();
    rooms.sort_unstable();
    rooms.dedup();
    rooms
}
