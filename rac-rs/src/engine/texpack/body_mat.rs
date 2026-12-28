//! [P85 BODY-MAT] Companion pages: `mods/<id>/body/<body>/mat-<colour page>.dds` beside the colour page of a detailed body (P83 BODY-PAGES).
//! R roughness, G metal, B glow, A relief (0 to 127, 64 = flat), linear. Form: our notes. The engine gets colour and companion
//! as one texture, the companion below (`viewer/studio/body_page.rs`). All colour pages of a body have one of the same square size, or the
//! body is drawn as if it had none. Without such files nothing here is called beyond one lookup per body.
use super::dds;
use super::name::TexName;
use crate::gsfull::layer_repl::Repl;
use rac_formats::level::Texture;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

type Pixels = Vec<[u8; 4]>;
pub(super) mod joined;

pub(crate) mod prefetch;

struct Body {
	files: Vec<PathBuf>,
	/// In the same order as the pack map. Only bodies with up to six pages are warmed.
	names: Vec<TexName>,
	/// Has every page a companion page? Empty: not known yet.
	known: OnceLock<bool>,
	refused: AtomicBool,
}

/// [P91 BODY-SCAN] The first opening of a file costs about 5 ms (the virus scanner), and there are thousands: threads look at them from the moment
/// the packs are listed (`start`), and `has` never waits for more than the pages of the body it is asked about.
struct Bodies {
	/// The packs this was made from: other packs = made again.
	packs: Arc<super::Packs>,
	by: HashMap<u64, Body>,
	/// `has` was called: every answer is final now.
	asked: AtomicBool,
	/// Other packs came: the threads end.
	gone: AtomicBool,
}

static BODIES: Mutex<Option<Arc<Bodies>>> = Mutex::new(None);
/// Companion pages being read or read: None inside = the file broke after the check of its header.
static LOADS: Mutex<Option<HashMap<(u64, TexName), Load>>> = Mutex::new(None);

struct Load {
	page: Arc<OnceLock<Option<Pixels>>>,
	/// Counts up: the oldest go first.
	turn: u64,
	/// Read ahead and not asked for yet. Nobody may ever ask.
	ahead: bool,
}
/// Pages being read ahead at one time (each is a thread), and the bytes of those that nobody took.
const AHEAD_READS: usize = 8;
const AHEAD_BYTES: usize = 64 << 20;
/// The bytes of all pages that lie here finished: a body can be asked for and never be drawn.
const ALL_BYTES: usize = 256 << 20;

/// The oldest finished pages go until the rest fits.
fn shed(l: &mut HashMap<(u64, TexName), Load>, ahead: bool, most: usize) {
	let mut idle: Vec<_> = l.iter().filter(|(_, v)| v.ahead || !ahead).filter_map(|(k, v)| Some((v.turn, *k, v.page.get()?.as_ref().map_or(0, |p| p.len() * 4)))).collect();
	let mut bytes: usize = idle.iter().map(|x| x.2).sum();
	if bytes <= most {
		return;
	}
	idle.sort_unstable_by_key(|x| x.0);
	for (_, k, n) in idle {
		if bytes <= most {
			break;
		}
		l.remove(&k);
		bytes -= n;
	}
}

/// May one more be read ahead? The oldest that nobody took go first.
fn room() -> bool {
	let mut l = LOADS.lock().unwrap_or_else(|e| e.into_inner());
	let Some(l) = l.as_mut() else { return true };
	if l.values().filter(|v| v.ahead && v.page.get().is_none()).count() >= AHEAD_READS {
		return false;
	}
	shed(l, true, AHEAD_BYTES);
	true
}

/// A level is left, or other packs came: all of it goes. Who still waits for a page asks again.
pub fn level_left() {
	if let Some(l) = &mut *LOADS.lock().unwrap_or_else(|e| e.into_inner()) {
		l.clear();
	}
}

fn on() -> bool {
	static ON: OnceLock<bool> = OnceLock::new();
	*ON.get_or_init(|| !std::env::var("RAC_BODY_MAT").is_ok_and(|v| v == "0"))
}

fn companion(colour: &Path) -> Option<PathBuf> {
	Some(colour.with_file_name(format!("mat-{}", colour.file_name()?.to_str()?)))
}

fn side(path: &Path) -> Option<(u32, u32, dds::Fmt)> {
	dds::peek(&crate::slim::part(path, 0, dds::PEEK_BYTES).ok()?)
}

/// Why this pair cannot be used; Ok(false): there is no companion.
fn pair(colour: &Path) -> Result<bool, &'static str> {
	let Some(mat) = companion(colour).filter(|p| crate::slim::is_file(p)) else { return Ok(false) };
	let (Some(c), Some(m)) = (side(colour), side(&mat)) else { return Err("no DDS picture") };
	if m.2 != dds::Fmt::Rgba8 {
		return Err("a companion page must be uncompressed");
	}
	if c.0 != c.1 || (c.0, c.1) != (m.0, m.1) || !(4..=2048).contains(&c.0) || !c.0.is_power_of_two() {
		return Err("a companion page must be square and as large as its colour page");
	}
	Ok(true)
}

impl Body {
	/// None: no page has a companion page. Err: the page for which the body is drawn without.
	fn look(&self) -> Option<Result<(), (&Path, &'static str)>> {
		let found: Vec<_> = self.files.iter().map(|f| (f, pair(f))).collect();
		if found.iter().all(|(_, r)| matches!(r, Ok(false))) {
			return None;
		}
		Some(match found.iter().find(|(_, r)| !matches!(r, Ok(true))) {
			None => Ok(()),
			Some((f, r)) => Err((f.as_path(), r.err().unwrap_or("the other pages of this body have a companion page, this one has none: all are drawn without"))),
		})
	}

	fn yes(id: u64) -> bool {
		eprintln!("texpack: body {id:016x} has companion pages (metal, roughness, glow, relief)");
		true
	}

	/// The final answer. A second caller waits for the first one, only for this body.
	fn settle(&self, id: u64) -> bool {
		*self.known.get_or_init(|| match self.look() {
			None => false,
			Some(Ok(())) => Self::yes(id),
			Some(Err((f, why))) => {
				crate::refused::note(f, why);
				false
			}
		})
	}

	/// Before anybody asked: only a yes is kept. While the installation still brings files a companion page may come later, so a no is looked at
	/// again when the first body is asked for.
	fn early(&self, id: u64) {
		if self.known.get().is_none() && matches!(self.look(), Some(Ok(()))) {
			self.known.get_or_init(|| Self::yes(id));
		}
	}
}

impl Bodies {
	fn new(packs: Arc<super::Packs>) -> Arc<Bodies> {
		let mut by: HashMap<u64, Body> = HashMap::new();
		let index = prefetch::enabled();
		for ((id, name), file) in &packs.bodies {
			let body = by.entry(*id).or_insert_with(|| Body {
				files: Vec::new(), names: Vec::new(), known: OnceLock::new(), refused: AtomicBool::new(false),
			});
			body.files.push(file.path.clone());
			if index && body.files.len() <= 6 {
				body.names.push(*name);
			}
		}
		Arc::new(Bodies { packs, by, asked: AtomicBool::new(false), gone: AtomicBool::new(false) })
	}

	/// Every body once, on up to 8 threads. Early threads end when `has` was called: the final round does the rest.
	fn each(self: &Arc<Self>, last: bool) -> Vec<std::thread::JoinHandle<()>> {
		let ids: Arc<Vec<u64>> = Arc::new(self.by.keys().copied().collect());
		let next = Arc::new(AtomicUsize::new(0));
		let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8).min(ids.len());
		let job = |_| {
			let (b, ids, next) = (self.clone(), ids.clone(), next.clone());
			let work = move || {
				while !b.gone.load(Relaxed) && (last || !b.asked.load(Relaxed)) {
					let Some(id) = ids.get(next.fetch_add(1, Relaxed)) else { return };
					if last {
						b.by[id].settle(*id);
					} else {
						b.by[id].early(*id);
					}
				}
			};
			std::thread::Builder::new().name("body scan".into()).spawn(work).ok()
		};
		(0..n).filter_map(job).collect()
	}

	fn has(self: &Arc<Self>, id: u64) -> bool {
		if !self.asked.swap(true, Relaxed) {
			self.each(true);
		}
		self.by.get(&id).is_some_and(|b| b.settle(id) && !b.refused.load(Relaxed))
	}

	fn refuse(&self, id: u64) {
		if let Some(b) = self.by.get(&id) && b.known.get() == Some(&true) && !b.refused.swap(true, Relaxed) {
			eprintln!("texpack: body {id:016x}: its mesh does not fit a companion page, drawn without");
		}
	}
}

/// The bodies of these packs, and whether they are new.
fn of(p: &Arc<super::Packs>) -> (Arc<Bodies>, bool) {
	let mut b = BODIES.lock().unwrap_or_else(|e| e.into_inner());
	if let Some(b) = b.as_ref().filter(|b| Arc::ptr_eq(&b.packs, p)) {
		return (b.clone(), false);
	}
	let new = Bodies::new(p.clone());
	if let Some(old) = b.replace(new.clone()) {
		old.gone.store(true, Relaxed);
	}
	(new, true)
}

/// The packs were just listed (`texpack::packs`, `refresh`, `reload`).
pub(super) fn start(p: &Arc<super::Packs>) {
	level_left(); // pages of other packs
	if on() && let (b, true) = of(p) {
		b.each(false);
	}
}

/// The installation: every page file is opened once, so that the first planet does not pay for it. The packs are listed anew (they may have come
/// after the start of this program); nothing is kept. The thread ends when all is done.
pub fn open_all() -> Option<std::thread::JoinHandle<()>> {
	let work = || {
		let t = std::time::Instant::now();
		let Some(p) = super::build().1.filter(|_| on()) else { return };
		let n = p.bodies.len();
		for h in Bodies::new(p).each(false) {
			let _ = h.join();
		}
		eprintln!("texpack: {n} body pages opened in {:.1} s", t.elapsed().as_secs_f32());
	};
	std::thread::Builder::new().name("body scan all".into()).spawn(work).ok()
}

/// Does every page of this body have a companion page?
pub fn has(id: u64) -> bool {
	on() && super::packs().is_some_and(|p| of(&p).0.has(id))
}

/// The mesh of this body has places outside its page (`body_page::place`): the body is drawn as if it had no companion pages.
pub fn refuse(id: u64) {
	let b = BODIES.lock().unwrap_or_else(|e| e.into_inner()).clone();
	if let Some(b) = b {
		b.refuse(id);
	}
}

fn read(colour: &Path) -> Option<Pixels> {
	let img = dds::load(&crate::slim::read(companion(colour)?).ok()?).ok()?;
	(img.fmt == dds::Fmt::Rgba8).then(|| img.levels.into_iter().next()).flatten().map(|l| l.as_chunks::<4>().0.to_vec())
}

/// The game's texels until the pack's page is there, or a page whose companion broke: rough paint, no metal, no glow, flat.
pub fn plain(t: Texture) -> Texture {
	let n = t.w * t.w;
	// The game's texture may be no square: the place on the page counts, not the pixel.
	let mut rgba: Pixels = if t.h == t.w { t.rgba } else { (0..n).map(|i| t.rgba[(i / t.w) * t.h / t.w * t.w + i % t.w]).collect() };
	rgba.extend(std::iter::repeat_n([128, 0, 0, 128], n));
	Texture { w: t.w, h: 2 * t.w, rgba }
}

fn stack(c: Texture, m: Option<&Pixels>, who: &str) -> Texture {
	match m {
		Some(m) if c.w == c.h && m.len() == c.rgba.len() => {
			let mut rgba = c.rgba;
			rgba.extend_from_slice(m);
			Texture { w: c.w, h: 2 * c.w, rgba }
		}
		_ => {
			eprintln!("texpack: {who}: its companion page could not be read, a plain surface instead");
			plain(c)
		}
	}
}

/// Start both reads without taking either result. Leave bodies with many paints to the normal lookup.
pub fn expect(id: u64) {
	if !super::hudrepl::enabled() { return }
	let Some(p) = super::packs() else { return };
	let warm = prefetch::enabled();
	if warm && let Some(scan) = prefetch::index(&p) {
		let Some(body) = scan.by.get(&id) else { return };
		if body.files.len() > 6 { return }
		if body.names.len() == body.files.len() {
			return expect_names(id, &body.names, true);
		}
	}
	// No companion scan, another pack, or an index built before the option was enabled.
	let names: Vec<_> = p.bodies.keys().filter(|k| k.0 == id).map(|k| k.1).take(7).collect();
	expect_names(id, &names, warm);
}

fn expect_names(id: u64, names: &[TexName], warm: bool) {
	if names.is_empty() || names.len() > 6 { return }
	let paired = has(id);
	for &name in names {
		let slot = super::hudrepl::lookup_body(id, &name);
		if warm && let Some(slot) = &slot { prefetch::rearm(slot); }
		if paired && room() {
			let data = load(id, &name, true);
			if let Some(slot) = slot { joined::link(&slot, &data); }
		}
	}
}

fn load(id: u64, name: &TexName, warm: bool) -> Arc<OnceLock<Option<Pixels>>> {
		let mut l = LOADS.lock().unwrap_or_else(|e| e.into_inner());
		let l = l.get_or_insert_default();
		if !l.contains_key(&(id, *name)) {
			shed(l, false, ALL_BYTES);
		}
		l.entry((id, *name))
			.and_modify(|v| v.ahead &= warm)
			.or_insert_with(|| {
				static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
				let cell = Arc::new(OnceLock::new());
				let (out, path) = (cell.clone(), super::packs().and_then(|p| p.bodies.get(&(id, *name)).map(|f| f.path.clone())));
				#[cfg(feature = "scene-winner")]
                let at = crate::viewer::gpu::pixels::epoch();
                let job = move || {
                    let _ = out.set(path.as_deref().and_then(read));
					// Publish first. A draw never waits for speculative mip levels.
                    if crate::viewer::gpu::pixels::enabled("page_batch") || crate::viewer::gpu::pixels::enabled("slot_batch") { crate::hot::idle(); }
					#[cfg(feature = "scene-winner")]
					if (warm || crate::viewer::gpu::pixels::enabled("page_batch")) && let Some(Some(m)) = out.get() {
						crate::viewer::studio::winner::pages::prepare_companion(m, at);
					}
					if warm { joined::data(&out); }
				};
				if std::thread::Builder::new().name("body page".into()).spawn(job).is_err() {
					let _ = cell.set(None);
				}
				Load { page: cell, turn: TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed), ahead: warm }
			})
			.page.clone()
}

/// A private build can read an already decoded companion without consuming it.
pub fn cached_page(id: u64, name: &TexName, colour: Texture) -> Result<Texture, Texture> {
	let cell = LOADS.try_lock().ok().and_then(|l| l.as_ref()?.get(&(id, *name)).map(|v| v.page.clone()));
	let Some(data) = cell.as_ref().and_then(|c| c.get()) else { return Err(colour) };
	Ok(stack(colour, data.as_ref(), "body"))
}

/// Take the colour only when the companion is available.
pub fn page(id: u64, name: &TexName, colour: impl FnOnce() -> Option<Repl>) -> Option<Repl> {
	page_with_room(id, name, |_, _| colour())
}

/// The decoder can size its first allocation for both planes. The load
/// still decides readiness and is consumed only after a successful poll.
pub(crate) fn page_with_room(id: u64, name: &TexName,
	colour: impl FnOnce(usize, &dyn Fn(&Arc<super::hudrepl::Slot>)) -> Option<Repl>) -> Option<Repl> {
	if !has(id) {
		return colour(0, &|_| {});
	}
	let load = load(id, name, false);
	let Some(m) = load.get() else { return Some(Repl::Pending) };
	let count = m.as_ref().map_or(0, Vec::len);
	// A normal lookup can encounter an unfinished colour after its
	// companion has arrived. Link only this existing request. The decoder
	// publishes the colour first and the live poll retains its own answer.
	let pending = |slot: &Arc<super::hudrepl::Slot>| {
		if (256 * 256..=1024 * 1024).contains(&count)
			&& crate::devtune::f32("paint_prime", 0.) > 0.5
			&& crate::devtune::f32("slot_fast", 0.) > 0.5
		{
			joined::link(slot, &load);
		}
	};
	let r = colour(count, &pending)?;
	let Repl::Done(c) = r else { return Some(r) };
	if let Some(l) = &mut *LOADS.lock().unwrap_or_else(|e| e.into_inner()) {
		l.remove(&(id, *name));
	}
	Some(Repl::Done(stack(c, m.as_ref(), &format!("body {id:016x}"))))
}

/// Shop and level-up scene: the page of this body, read at once (their loader runs beside the game). The disc's texture has no name there. So:
/// `one` = the mesh wears one page only, then every file of the body is that page (one drawing under the names it has on the maps); else the body
/// must have one file. None: no companion page, or several pages that nothing tells apart.
pub fn single(id: u64, one: bool) -> Option<Texture> {
	if !has(id) {
		return None;
	}
	let p = super::packs()?;
	let mut files: Vec<_> = p.bodies.iter().filter(|((b, _), _)| *b == id).map(|(_, f)| f).collect();
	files.sort_by(|a, b| a.path.cmp(&b.path));
	if files.len() > 1 && !one {
		eprintln!("texpack: body {id:016x}: {} pages and a mesh that wears several, the shop shows it without them", files.len());
		return None;
	}
	let f = *files.first()?;
	let img = super::repl::load_file(f).ok()?;
	let (w, h) = (img.w as usize, img.h as usize);
	let rgba = match img.fmt {
		dds::Fmt::Rgba8 => img.levels.into_iter().next()?.as_chunks::<4>().0.to_vec(),
		_ => return None,
	};
	Some(stack(Texture { w, h, rgba }, read(&f.path).as_ref(), &format!("body {id:016x}")))
}

/// Names of the level's moby textures (texture key -> its names) that some detailed body has a page for. Not `prepared::moby_name`: that one
/// knows a name only when a texture pack has a file for it, and a body's own page must not depend on another pack.
static LEVEL: Mutex<Option<HashMap<u32, Vec<TexName>>>> = Mutex::new(None);

/// At each level load (`prepared::prepare`).
pub fn note_level(srcs: &[super::source::TexSource], packs: &super::Packs) {
	let known: HashSet<TexName> = packs.bodies.keys().map(|(_, n)| *n).collect();
	let mut m: HashMap<u32, Vec<TexName>> = HashMap::new();
	if !known.is_empty() {
		for t in srcs.iter().filter(|t| matches!(t.group, crate::level::TextureGroup::Moby)) {
			let names = super::names::texture_names(t, super::mods::MipNames::Both);
			let of: Vec<_> = names.into_iter().filter(|n| n.level == 0 && known.contains(&n.name)).map(|n| n.name).collect();
			if !of.is_empty() {
				m.insert(crate::level::texture_key(t.group, t.index as u32), of);
			}
		}
	}
	*LEVEL.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
}

/// The name of the level texture `key` under which the body `id` has a page.
pub fn level_page(id: u64, key: u32) -> Option<TexName> {
	let p = super::packs()?;
	LEVEL.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&key)?.iter().find(|n| p.bodies.contains_key(&(id, **n))).copied()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_companion_stands_in_front_of_the_name() {
		let c = Path::new("body/01/1-2-00001ddb.dds");
		let m = companion(c).unwrap();
		assert_eq!(m, Path::new("body/01/mat-1-2-00001ddb.dds"));
		assert!(super::super::name::parse_file_name(m.file_name().unwrap().to_str().unwrap()).is_none(), "never a colour page");
	}

	#[test]
	fn colour_above_companion_below() {
		let c = || Texture { w: 1, h: 1, rgba: vec![[9, 8, 7, 255]] };
		let t = stack(c(), Some(&vec![[1, 2, 3, 128]]), "test");
		assert_eq!((t.w, t.h, t.rgba), (1, 2, vec![[9, 8, 7, 255], [1, 2, 3, 128]]));
		assert_eq!(stack(c(), None, "test").rgba[1], [128, 0, 0, 128]);
		let wide = plain(Texture { w: 2, h: 1, rgba: vec![[1; 4], [2; 4]] });
		assert_eq!((wide.w, wide.h, wide.rgba[..4].to_vec()), (2, 4, vec![[1; 4], [2; 4], [1; 4], [2; 4]]));
	}

	fn dds(side: u32) -> Vec<u8> {
		let mut b = vec![0u8; 128];
		b[..4].copy_from_slice(b"DDS ");
		for (at, v) in [(4, 124), (8, 0x100f), (12, side), (16, side), (76, 32), (80, 0x41), (88, 32), (92, 0xff), (96, 0xff00), (100, 0xff_0000), (104, 0xff00_0000)] {
			b[at..at + 4].copy_from_slice(&u32::to_le_bytes(v));
		}
		b.resize(128 + (side * side * 4) as usize, 128);
		b
	}

	/// The scan as it was before the threads: all bodies, one after the other.
	fn old(p: &super::super::Packs) -> HashSet<u64> {
		let mut by: HashMap<u64, Vec<bool>> = HashMap::new();
		for ((id, _), f) in &p.bodies {
			by.entry(*id).or_default().push(pair(&f.path) == Ok(true));
		}
		by.into_iter().filter(|(_, v)| v.iter().all(|y| *y)).map(|(id, _)| id).collect()
	}

	#[test]
	fn the_threads_find_what_the_old_scan_found() {
		use super::super::{Packs, index::PackIndex, mods};
		let root = std::env::temp_dir().join(format!("body_scan_{}", std::process::id()));
		let mut bodies = HashMap::new();
		for id in 0..40u64 {
			let dir = root.join(format!("{id:016x}"));
			std::fs::create_dir_all(&dir).unwrap();
			for k in 0..3u64 {
				let c = dir.join(format!("{:016x}-{:016x}-00001ddb.dds", id + 1, k + 1));
				std::fs::write(&c, dds(8)).unwrap();
				// 1: no companion at all, 2: one missing, 3: one of another size, 4: one broken, 0: all right
				match (id % 5, k) {
					(1, _) | (2, 1) => {}
					(3, 1) => std::fs::write(companion(&c).unwrap(), dds(4)).unwrap(),
					(4, 1) => std::fs::write(companion(&c).unwrap(), b"no picture").unwrap(),
					_ => std::fs::write(companion(&c).unwrap(), dds(8)).unwrap(),
				}
			}
			let mut own = PackIndex::new();
			own.scan_dir(&dir, 0);
			bodies.extend(own.into_files().map(|(n, f)| ((id, n), f)));
		}
		let p = Arc::new(Packs { active: mods::Active::default(), index: PackIndex::new(), bodies, mip_names: mods::MipNames::Both });
		let want = old(&p);
		assert_eq!((p.bodies.len(), want.len()), (120, 8));
		let all = |b: &Arc<Bodies>| (0..41).filter(|&id| b.has(id)).collect::<HashSet<u64>>();
		let wait = |v: Vec<std::thread::JoinHandle<()>>| v.into_iter().for_each(|h| h.join().unwrap());
		// Asked without, during and after the early round.
		assert_eq!(all(&Bodies::new(p.clone())), want);
		let b = Bodies::new(p.clone());
		let early = b.each(false);
		assert_eq!(all(&b), want);
		wait(early);
		// A refusal in the middle of both rounds stays.
		let b = Bodies::new(p.clone());
		let early = b.each(false);
		assert!(b.has(5));
		b.refuse(5);
		b.refuse(1); // no companion pages: nothing to refuse
		wait(early);
		wait(b.each(true));
		assert_eq!(all(&b), want.iter().copied().filter(|&id| id != 5).collect());
		// A companion page that comes after the early round, before anybody asks.
		let b = Bodies::new(p.clone());
		wait(b.each(false));
		assert!(b.by[&2].known.get().is_none() && b.by[&5].known.get() == Some(&true));
		for f in &b.by[&2].files {
			std::fs::write(companion(f).unwrap(), dds(8)).unwrap();
		}
		assert!(b.has(2));
		let _ = std::fs::remove_dir_all(&root);
	}
}
