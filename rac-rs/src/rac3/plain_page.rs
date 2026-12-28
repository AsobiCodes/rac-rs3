//! [P83 OWN-PAGE] A detailed body can bring a page (texture) with a layout of its own. The PS2 mesh of the same body, drawn from farther
//! away, uses the same texture word, so it got that page too and showed patches of the wrong places. Here such a PS2 mesh gets a texture key
//! of its own with the page behind the detailed one: that of the packs, else the game's own texels. Which bodies: the engine compares the two
//! meshes (`studio::Casting::own_page`). Bodies whose new page keeps the layout share one page as before.
//! [P83 BODY-PAGES] The other way round, a detailed mesh gets a key of its own when its body has pages for itself alone in the pack.
use rac_engine::gsfull::layer_repl::Repl;
use rac_engine::gsfull::{texreq, texreq_name};
use rac_formats::level::Texture;
use rac_formats::mesh::Mesh;
use rac_formats::mobies::KEY_MASK;
use std::collections::HashMap;

/// Texture key group (free: 0x20 the GS textures, 0x21 and 0x24 the wardrobes).
const GROUP: u32 = 0x25;

mod exchange;
mod quick;
mod calm; // one body, one look
mod paged; // [P85 BODY-MAT]
mod turn; // [P89 PAINT]
use rac_engine::texpack::{body_mat, name::TexName, veil};
use turn::{Act, Ask, Turn};

#[derive(Clone, Copy)]
enum From {
	Gs(u64),
	Level(u32),
}

/// Which other page a mesh gets.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Set {
	/// The one behind the detailed bodies' own pages.
	Under,
	/// The one of this body alone.
	Body(u64),
	/// The shared one without its faint stains (calm.rs).
	Calm,
}

#[derive(Clone)]
struct Page {
	key: u32,
	from: From,
	set: Set,
	turn: Turn<TexName>,
	/// The name the packs were asked with last.
	name: Option<TexName>,
	/// Some unit wears the body now: only then the page is asked for (a weapon put away is not).
	worn: bool,
}

/// [P83 PAGE-WAIT] A detailed body that waits for its pages: (alias, its texture keys with the TEX0 word of a GS texture, fields left).
pub type Waiting = (u32, Vec<(u32, Option<u64>)>, u32);

/// Fields a body waits at most (10 s): a file that never arrives must not keep the PS2 body for ever.
pub const PAGE_WAIT: u32 = 500;

/// The texture keys of `mesh`, each once.
pub fn keys(mesh: &Mesh, gs: &HashMap<u32, u64>) -> Vec<(u32, Option<u64>)> {
	let mut k: Vec<u32> = if quick::on() {
		let mut v = Vec::new();
		for &(material, _) in &mesh.faces {
			let key = material & KEY_MASK;
			if v.last() != Some(&key) { v.push(key); }
		}
		v
	} else { mesh.faces.iter().map(|f| f.0 & KEY_MASK).collect() };
	k.sort_unstable();
	k.dedup();
	k.into_iter().map(|k| (k, gs.get(&k).copied())).collect()
}

#[derive(Default)]
pub struct Plain {
	/// A private decode must leave the live companion cache untouched.
	private_body: Option<fn(u64, &TexName) -> Option<Repl>>,
	/// By the key of the shared page.
	pages: HashMap<(Set, u32), Page>,
	/// [P89 PAINT] Bodies whose mesh does not fit the game's page, with their units: the PS2 mesh stands in when a page is missing.
	watch: HashMap<u64, Vec<u32>>,
	/// The mesh in work has pages of its own, but none for the texture that lies there now: it gets a place for a later one.
	lacking: bool,
	/// `bodies` has news.
	moved: bool,
	/// Unit -> the body it wears.
	units: HashMap<u32, u64>,
	/// By their key: pages that are being smoothed beside the game (calm.rs).
	calming: HashMap<u32, calm::Calming>,
}

/// [P89 PAINT] The game's picture in the form of the body's pages.
fn dressed(set: Set, t: Texture) -> Texture {
	if matches!(set, Set::Body(id) if body_mat::has(id)) { body_mat::plain(t) } else { t }
}

impl From {
	fn name(self) -> Option<TexName> {
		match self {
			From::Gs(t) => texreq_name::named(t),
			From::Level(_) => None, // never changes
		}
	}

	/// None: the shared page is the right one.
	fn page(self, set: Set) -> Option<Repl> {
		match (set, self) {
			(Set::Under, From::Gs(t)) => texreq_name::under(t),
			(Set::Under, From::Level(k)) => texreq_name::under_key(k),
			(Set::Body(id), From::Gs(t)) => texreq_name::body(id, t),
			(Set::Body(id), From::Level(k)) => texreq_name::body_key(id, k),
			(Set::Calm, From::Level(k)) => rac_engine::texpack::prepared::moby_name(k).map(|n| rac_engine::gsfull::layer_repl::replace_named(&n)),
			(Set::Calm, From::Gs(_)) => None,
		}
	}
}

impl Plain {
	pub(crate) fn private_body(&mut self, read: Option<fn(u64, &TexName) -> Option<Repl>>) {
		self.private_body = read;
	}

	/// Smoothers remain with the live frame.
	pub(crate) fn stable(&self) -> bool {
		!self.moved && !self.full()
	}

	pub(crate) fn carry(&mut self, live: &Self) {
		for (k, p) in &live.pages {
			if let Some(next) = self.pages.get_mut(k) {
				next.turn = p.turn;
				next.name = p.name;
			}
		}
	}

	pub(crate) fn swap_pages(&mut self, live: &mut Self) {
		std::mem::swap(&mut self.calming, &mut live.calming);
		std::mem::swap(self, live);
	}

	pub(crate) fn snapshot_bytes(&self) -> usize {
		(self.pages.capacity() + self.watch.capacity() + self.units.capacity()) * 512
			+ self.watch.values().map(|v| v.capacity() * 4).sum::<usize>()
	}

	pub(crate) fn snapshot(&self) -> Option<Self> {
		self.stable().then(|| Self {
			pages: self.pages.clone(),
			watch: self.watch.clone(),
			units: self.units.clone(),
			..Self::default()
		})
	}

	/// Moves the faces of `mesh` from the shared pages to those of `set`. `gs`: texture key -> TEX0 word; `level`: the texels of
	/// a level texture key.
	pub fn give(&mut self, set: Set, mesh: &mut Mesh, gs: &HashMap<u32, u64>, level: impl Fn(u32) -> Option<Texture>, tex: &mut rac_engine::viewer::gpu::plan64::Images) {
		let _span = rac_engine::viewer::profile::span("body_give");
		let fast = quick::on();
		let owns = matches!(set, Set::Body(id) if texreq_name::owns(id));
		self.lacking = matches!(set, Set::Body(id) if owns && {
			let k = keys(mesh, gs);
			(self.watch.contains_key(&id) || k.iter().any(|k| k.1.is_some())) && !k.into_iter().any(|(k, t)| texreq_name::covered(id, k, t))
		}); // [P89 PAINT]
		if self.give_paged(set, mesh, gs, &level, tex) {
			return; // [P85 BODY-MAT]
		}
		if fast {
			// A normal body with no pack entries, existing pages or private
			// reader has no key to substitute. give_paged ran first so its
			// UV checks and companion refusal still happen.
			if !owns && self.private_body.is_none() && matches!(set, Set::Body(id) if !body_mat::has(id))
				&& !self.pages.keys().any(|&(s, _)| s == set)
			{
				return;
			}
			let mut own = quick::Remap::default();
			for f in &mut mesh.faces {
				let k = f.0 & KEY_MASK;
				if let Some(n) = own.get(k, || self.key_of(set, k, gs, &level, tex)) {
					f.0 = f.0 & 0xf << 24 | n;
				}
			}
			return;
		}
		let mut own: HashMap<u32, Option<u32>> = HashMap::new();
		for f in &mut mesh.faces {
			let k = f.0 & KEY_MASK;
			let n = *own.entry(k).or_insert_with(|| self.key_of(set, k, gs, &level, tex));
			if let Some(n) = n {
				f.0 = f.0 & 0xf << 24 | n; // no K code: the page has no mip chain of the game's
			}
		}
	}

	fn key_of(&mut self, set: Set, k: u32, gs: &HashMap<u32, u64>, level: &impl Fn(u32) -> Option<Texture>, tex: &mut rac_engine::viewer::gpu::plan64::Images) -> Option<u32> {
		if let Some(p) = self.pages.get(&(set, k)) {
			return Some(p.key);
		}
		let fast = quick::on();
		let from = gs.get(&k).map_or(From::Level(k), |&t| From::Gs(t));
		let name = from.name();
		// The same page under another texture word (the game moves the words of a film figure): it is there already, nobody waits for it again.
		let twin = name.filter(|_| matches!(set, Set::Body(_))).and_then(|n| self.pages.values().find(|p| p.set == set && p.turn.holds(n))).and_then(|p| tex.handle(&p.key));
		if fast && let Some(t) = twin.as_ref() {
			// Each TEX0 keeps its own Turn. Repainting one key replaces just
			// its Arc in Images, so the two immutable pages can start shared.
			return self.attach(set, k, from, name, t.clone(), true, false, tex);
		}
		let answer = match (twin, set, self.private_body) {
			(Some(t), ..) => Some(Repl::Done(Texture { w: t.w, h: t.h, rgba: t.rgba.clone() })),
			(None, Set::Body(id), Some(read)) => {
				let n = match from {
					From::Gs(_) => name,
					From::Level(k) => body_mat::level_page(id, k).or_else(|| rac_engine::texpack::prepared::moby_name(k)),
				};
				n.and_then(|n| read(id, &n))
			}
			_ => from.page(set),
		};
		// [P89 PAINT] A place for the page of a later paint, or of the weapon whose texture is still to come.
		if answer.is_none() && !self.lacking {
			return None;
		}
		let bare = answer.is_none() && matches!(set, Set::Body(id) if self.watch.contains_key(&id));
		let own = || match from {
			From::Gs(t) => texreq::get_versioned(t).map(|(x, _)| Texture { w: x.w, h: x.h, rgba: x.rgba.clone() }),
			From::Level(k) => level(k),
		};
		let (page, done) = match answer {
			Some(Repl::Done(mut t)) => {
				let body = matches!(set, Set::Body(_));
				let original = if fast && body { None } else { own() };
				if let (Some(own), false) = (original, body) {
					veil::keep(k, &own, &mut t);
				}
				(t, true)
			}
			_ => (own()?, false),
		};
		let page = if done { page } else { dressed(set, page) }; // [P85 BODY-MAT]
		self.attach(set, k, from, name, std::sync::Arc::new(page), done, bare, tex)
	}

	#[allow(clippy::too_many_arguments)]
	fn attach(&mut self, set: Set, k: u32, from: From, name: Option<TexName>, page: std::sync::Arc<Texture>, done: bool, bare: bool,
		tex: &mut rac_engine::viewer::gpu::plan64::Images) -> Option<u32> {
		let key = GROUP << 16 | (self.pages.len() as u32 + 1).min(0xffff);
		let who = match set { Set::Under | Set::Calm => "the PS2 mesh keeps its own".to_string(), Set::Body(id) => format!("body {id:016x} has its own") };
		eprintln!("studio: {who} page {k:#x} -> {key:#x}, {}x{}{}", page.w, page.h, if done { "" } else if bare { " (none of this name: the PS2 body stays)" } else { " (the game's texels for now)" });
		tex.share(key, page);
		self.pages.insert((set, k), Page { key, from, set, turn: Turn::new(done, bare, name), name, worn: true });
		Some(key)
	}

	/// Pages that are still being smoothed: the first picture of a level waits for them.
	pub fn calming(&self) -> usize {
		self.calming.len()
	}

	/// Is the packs' page of `key` still being decoded?
	pub fn open(&self, key: u32) -> bool {
		key >> 16 == GROUP && self.pages.values().any(|p| p.key == key && p.turn.open())
	}

	/// [P91] A unit wears one body: the ship's three hulls share one address, and the word about an earlier one held the new one back. Called for
	/// every new model, also for one that needs no watch.
	pub fn forget(&mut self, alias: u32, id: u64) {
		for (&other, units) in &mut self.watch {
			if other != id {
				units.retain(|&a| a != alias);
			}
		}
	}

	/// [P89 PAINT] The body `id`, unit `alias`, has a layout of its own: without a page the PS2 mesh is drawn.
	pub fn watch(&mut self, id: u64, alias: u32) {
		self.forget(alias, id);
		let v = self.watch.entry(id).or_default();
		if !v.contains(&alias) {
			v.push(alias);
		}
		self.moved = true;
	}

	/// [P89 PAINT] The unit is built with the body `id` (one unit holds every weapon in turn).
	pub fn wear(&mut self, unit: u32, id: u64) {
		if self.units.insert(unit, id) == Some(id) {
			return;
		}
		for ((set, _), p) in &mut self.pages {
			if let Set::Body(b) = set {
				p.worn = self.units.values().any(|u| u == b);
			}
		}
	}

	/// [P89 PAINT] The game's texture `t` has other texels: its pages are asked for again when it has another name too.
	pub fn renew(&mut self, t: u64) {
		for p in self.pages.values_mut().filter(|p| matches!(p.from, From::Gs(x) if x == t)) {
			let before = p.turn.bare;
			p.name = texreq_name::named(t);
			p.turn.changed(p.name);
			self.moved |= p.turn.bare != before;
		}
	}

	/// [P89 PAINT] After a change only: every watched unit, and whether its PS2 mesh has to stand in.
	pub fn bodies(&mut self) -> Vec<(u32, bool)> {
		if !std::mem::take(&mut self.moved) {
			return Vec::new();
		}
		let bare = |id: u64| {
			let mut own = self.pages.values().filter(|p| p.set == Set::Body(id)).peekable();
			own.peek().is_some() && own.all(|p| p.turn.bare)
		};
		self.watch.iter().flat_map(|(&id, v)| v.iter().map(move |&a| (a, id))).map(|(a, id)| (a, bare(id))).collect()
	}

	/// Each field: pages whose file has been decoded since; their keys go to `changed`.
	pub fn refresh(&mut self, tex: &mut rac_engine::viewer::gpu::plan64::Images, changed: &mut Vec<u32>) {
		let compare = cfg!(panic = "unwind") && rac_engine::devtune::f32("refresh_batch", 1.) > 0.5;
		let differs = |old: Option<&Texture>, t: &Texture| !compare || old.is_none_or(|o| (o.w, o.h) != (t.w, t.h) || o.rgba != t.rgba);
		// A body built while another one's picture lay in its texture has no page: asked again as soon as the name is another one, also when the
		// texels themselves did not change (Clank stayed the PS2 one for a whole film).
		for p in self.pages.values_mut().filter(|p| p.worn && p.turn.bare) {
			let now = p.from.name();
			if now != p.name {
				p.name = now;
				p.turn.changed(now);
			}
		}
		for p in self.pages.values_mut().filter(|p| !p.turn.done && p.worn) {
			if let Some(c) = self.calming.get_mut(&p.key) {
				let (page, last) = calm::follow(p, c, tex);
				if let Some(t) = page.filter(|t| differs(tex.get(&p.key), t)) {
					tex.share(p.key, t);
					changed.push(p.key);
				}
				if last {
					p.turn.done = true;
					self.calming.remove(&p.key);
				}
				continue;
			}
			let name = p.from.name();
			let (ask, page) = match p.from.page(p.set) {
				Some(Repl::Done(t)) => (Ask::Got, Some(if p.set == Set::Calm { calm::calm(t) } else { t })),
				Some(Repl::Pending) => (Ask::Wait, None),
				_ => (Ask::No, None),
			};
			let before = p.turn.bare;
			let page = match (page, tex.get(&p.key), p.set) {
				(Some(mut t), Some(old), Set::Under | Set::Calm) => {
					veil::keep(p.key, old, &mut t); // the game's own texels until now
					Some(t)
				}
				(page, ..) => page,
			};
			let page = match p.turn.step(ask, name, matches!(p.set, Set::Body(_)), matches!(p.set, Set::Body(id) if self.watch.contains_key(&id))) {
				Act::Keep => None,
				// The same drawing under another name goes to no card again.
				Act::Take => page.filter(|n| tex.get(&p.key).is_none_or(|o| (o.w, o.h) != (n.w, n.h) || o.rgba != n.rgba)),
				Act::Game => match p.from {
					From::Gs(t) => texreq::get_versioned(t).map(|(x, _)| dressed(p.set, Texture { w: x.w, h: x.h, rgba: x.rgba.clone() })).filter(|t| differs(tex.get(&p.key), t)),
					From::Level(_) => None,
				},
			};
			self.moved |= p.turn.bare != before;
			if let Some(t) = page {
				tex.insert(p.key, t);
				changed.push(p.key);
			}
		}
	}
}
