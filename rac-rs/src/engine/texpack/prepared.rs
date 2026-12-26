//! A level's texture-pack replacements in two halves (engine split stage E6, the R&C2 pack): `prepare` names the level's textures and
//! picks the pack files on any thread (it reads only the level and the textures it is given), `Prepared::start` starts the loaders
//! and leaves the replacements for the scene build of the calling thread (`repl::set_thread_repl`). R&C1 runs both on its level job
//! thread (`level_loaded`); R&C2 decodes the level on a worker and builds the scene on the render thread (`adopt`).

use super::repl::{self, Job};
use super::{jobs, names, packs, refresh, source};
use crate::level::{Level, Texture};
use std::collections::HashMap;

/// The replacement jobs of one level, ready to start.
pub struct Prepared {
	level: u32,
	jobs: Vec<Job>,
	opaque: Vec<u32>,
	/// The game's own pictures that are nowhere solid (veil.rs).
	veils: HashMap<u32, std::sync::Arc<Texture>>,
	/// [062 TRAVEL] The loaders run already (`begin`).
	running: Option<std::sync::Arc<repl::LevelRepl>>,
}

impl Prepared {
	/// Apply the same coverage rule to the base image and its authored mip levels.
	pub fn opaque_keys(&mut self, keys: &[u32]){
		self.opaque=keys.to_vec();
	}
	pub(super) fn jobs(&self) -> &[Job] {
		&self.jobs
	}

	/// Starts the loader threads and leaves the registry for the next scene build on this thread; nothing when no file matched.
	pub fn start(mut self) {
		self.begin();
		if let Some(r) = self.running { repl::set_thread_repl(Some(r)); }
	}

	/// Starts the loader threads before the scene build is there to take the result (the game is still on its way to the level). A `Prepared`
	/// that is dropped then ends them.
	pub fn begin(&mut self) {
		if !self.jobs.is_empty() {
			let r = repl::LevelRepl::with_opaque(self.level,std::mem::take(&mut self.jobs),&self.opaque,std::mem::take(&mut self.veils));
			r.start(jobs::level_threads());
			self.running = Some(r);
		}
	}

	/// Number of world textures that have a replacement.
	pub fn len(&self) -> usize {
		self.running.as_ref().map_or(self.jobs.len(), |r| r.len())
	}

	pub fn is_empty(&self) -> bool {
		self.len() == 0
	}
}

/// The render thread's half for a game that prepared its level elsewhere: the scene build that runs next on this thread gets `p`'s
/// replacements, or none (what the previous level left is dropped).
pub fn adopt(p: Option<Prepared>) {
	repl::set_thread_repl(None);
	if let Some(p) = p {
		p.start();
	}
}

/// With a textures mod active: the PCSX2 names of the level's textures (`source::level_sources`), the pack files they find (the
/// PAL <-> USA twin names too when `twins`: R&C1's table) and the jobs for the textures in `textures` (`exclude` keys keep their
/// original). None with no mod active (nothing else runs then) or when the level's tables cannot be read.
/// [P6c] The names of the level's moby-group textures that have a pack file (level 0), by texture key: the level-file moby classes
/// (crates, small robots) take their texels from the level file, not from GS memory, and ask the pack by this name (`moby_name`).
static MOBY_NAMES: std::sync::Mutex<Option<HashMap<u32, super::name::TexName>>> = std::sync::Mutex::new(None);

fn note_moby_names(hits: &names::LevelHits) {
	let m: HashMap<u32, super::name::TexName> = hits.hits.iter().filter(|(n, _)| matches!(n.group, crate::level::TextureGroup::Moby) && n.level == 0).map(|(n, _)| (crate::level::texture_key(n.group, n.index as u32), n.name)).collect();
	*MOBY_NAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
}

/// [P6c] The pack-hit name of the level texture `key` of the moby group (None: no pack hit / not a moby texture / no level yet).
pub fn moby_name(key: u32) -> Option<super::name::TexName> {
	MOBY_NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&key).copied()
}

/// The pack files of the scenery's pictures (every group but the live bodies) of each map that was prepared, by texture key.
static WORLD: std::sync::Mutex<std::collections::BTreeMap<u32, HashMap<u32, super::index::PackFile>>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

fn note_world(level: u32, hits: &names::LevelHits) {
	let mut m = HashMap::new();
	for (n, f) in hits.hits.iter().filter(|(n, _)| !matches!(n.group, crate::level::TextureGroup::Moby) && n.level == 0) {
		m.entry(crate::level::texture_key(n.group, n.index as u32)).or_insert_with(|| f.clone());
	}
	WORLD.lock().unwrap_or_else(|e| e.into_inner()).insert(level, m);
}

/// The scenery pictures `keys` of a map as the active packs have them, decoded. A key without a file is not in the list; nothing before
/// the map was prepared.
pub fn world_pictures(level: usize, keys: &[u32]) -> Vec<(u32, Texture)> {
	let want: Vec<_> = {
		let all = WORLD.lock().unwrap_or_else(|e| e.into_inner());
		let Some(m) = all.get(&(level as u32)) else { return Vec::new() };
		keys.iter().filter_map(|k| Some((*k as usize, m.get(k)?.clone()))).collect()
	};
	super::extra_hd::decode_all(&want).into_iter().map(|(k, t)| (k as u32, t)).collect()
}

pub fn prepare(l: &Level, textures: &HashMap<u32, Texture>, exclude: &[u32], twins: bool) -> Option<(Prepared, names::LevelHits)> {
	refresh();
	let p = packs()?;
	let t = std::time::Instant::now();
	let (srcs, skipped) = match source::level_sources(l) {
		Ok(s) => s,
		Err(e) => {
			eprintln!("texpack: level {}: cannot read the texture tables: {e}", l.id);
			return None;
		}
	};
	let hits = if twins { names::resolve(&srcs, p.mip_names, &p.index) } else { names::resolve_with(&srcs, p.mip_names, &p.index, &super::xmap::XMap::default()) };
	eprintln!(
		"texpack: level {}: {} textures ({} unreadable), {} names, {} found in the active packs ({} through the PAL/USA name map; {} textures with a replacement), {:.0} ms",
		l.id, hits.textures, skipped, hits.names, hits.hit_names, hits.mapped_names, hits.textures_hit, t.elapsed().as_secs_f64() * 1000.0
	);
	// [P6b] RAC_TEXPACK_DBG=1: which table entries found a file (pack makers, size tests).
	if std::env::var("RAC_TEXPACK_DBG").is_ok_and(|v| v == "1") {
		for (n, f) in &hits.hits {
			eprintln!("texpack hit: level {} group {} index {} mip {} {}", l.id, n.group as u32, n.index, n.level, f.path.display());
		}
	}
	note_moby_names(&hits);
	note_world(l.id as u32, &hits);
	super::body_mat::note_level(&srcs, &p); // [P88 BODY-NAMES]
	// [P6c] RAC_TEXPACK_DBG=2: every moby-group level texture's name (pack makers: the level-file moby classes' textures).
	if std::env::var("RAC_TEXPACK_DBG").is_ok_and(|v| v == "2") {
		for t in srcs.iter().filter(|t| matches!(t.group, crate::level::TextureGroup::Moby)) {
			for n in names::texture_names(t, p.mip_names).into_iter().filter(|n| n.level == 0) {
				eprintln!("texpack name: key {} {} {}x{}", crate::level::texture_key(t.group, t.index as u32), n.name.stem(true), t.w, t.h);
			}
		}
	}
	let jobs = jobs::make_jobs(&srcs, &hits, textures, exclude);
	let veils = super::veil::of_level(jobs.iter().map(|j| j.key), textures);
	Some((Prepared { level: l.id as u32, jobs, opaque: Vec::new(), veils, running: None }, hits))
}
