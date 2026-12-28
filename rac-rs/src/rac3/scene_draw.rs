//! [R3W6] R&C3 mobies on the window thread: the RAM classes the game thread decoded (scene.rs) become engine prop meshes (one
//! class id = the class header address), their GS textures are asked from `gsfull::texreq` (a class waits for them; [b21 T] one
//! still missing many after a while stays with the overlay, tex_wait.rs), and each field's records become props in a pool of slots per class (R&C2's
//! props.rs pool, without its parts, tints, screen spots and texture refreshes). Draws use the current palette with the local skin cache.

pub(crate) mod body64;
pub(crate) mod gear;
mod kept;
mod lease;
mod repaint;
mod prop_frame;
pub(crate) mod retire;
mod shot;
use crate::scene::{MobyRec, RamClass};
use rac_engine::gsfull::{texreq, texreq_mips};
use rac_engine::prop::{Kind, Prop, Sched};
use rac_engine::texpack::veil;
use rac_engine::viewer::{Gpu, Posed};
use rac_formats::level::Texture;
use rac_formats::mesh::Mesh;
use rac_formats::mobies::{MobyClass, FLAT_SLOT, GADGET_TEXTURE_BASE};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Texture key group of the GS textures (R&C2's RAM_GROUP; the level's own textures use lower groups).
pub(crate) const RAM_GROUP: u32 = 0x20;
const WHITE_KEY: u32 = RAM_GROUP << 16;
/// Fields a class waits for its GS textures before it is drawn with its last texels in their place (a class missing many stays with
/// the overlay, tex_wait.rs); a texture that arrives later is still taken (`Props::late`).
const TEX_WAIT: u64 = 100;
/// The texel of a texture that has not arrived (mid grey: white glared next to the PS2 picture's dark robots and crates, run w8a).
const MISSING: [u8; 4] = [112, 112, 112, 255];
/// [R3W8] The VU1 program that draws mobies: texreq reads a class's words at its draws [C: run w7a log "texreq: kept 8005828621b10700
/// ... path 1 prog 11" = the hero's word; R&C2 scene.rs MOBY_PROG, same program table vif_rc2.rs].
pub(crate) const MOBY_PROG: u8 = 11;

/// The face-key TEX1 K code of GS texture `t0` (R&C2 props.rs `k_code`; 0 without mip registers, L != 0 or a full K table).
fn k_code(t0: u64) -> u32 {
	let Some(r) = texreq_mips::regs(t0) else { return 0 };
	let (k, l) = texreq_mips::k_l(r[0]);
	if l != 0 {
		return 0;
	}
	rac_formats::mobies::intern_k(k)
}

/// Registers the mip chain of GS texture `t0` (key `tk`, level 0 `l0`) with the engine (R&C2 props.rs `ram_chain` without its
/// screen-read levels): the VRAM ring keeps only the levels a far class samples, so a far class must sample its own levels.
fn ram_chain(tk: u32, t0: u64, l0: &Texture) {
	let chain = texreq_mips::chain(t0).filter(|_| k_code(t0) != 0).map(|c| {
		std::iter::once(Texture { w: l0.w, h: l0.h, rgba: l0.rgba.clone() }).chain(c.iter().take(3).map(|m| Texture { w: m.w, h: m.h, rgba: m.rgba.clone() })).collect()
	});
	rac_engine::viewer::gpu::register_runtime_chain(tk, chain);
}

/// The colour override of a moby with flag +0x34 & 0x10 [C level 14 draw routine 0x42ccd0 / 0x42da88: the word +0x78 goes into
/// the moby's VU header at +0xac, its top byte replaced by the draw alpha]: the vertices of the class's tail packets (vertex table
/// header +0x0e non-zero, `MobyClass::colour_start`) are drawn unlit in that colour times the texture, whatever the joint count
/// [C PS2 pixel log of Clank's eye: vertex colour = the word, the body's vertices lit grey]. R&C2's pack tints only the last
/// packet of classes with at most one joint.
fn class_tint(tint: Option<u32>, c: &MobyClass) -> Option<([f32; 3], usize)> {
	tint_from(tint, c.colour_start, c.mesh.positions.len())
}

/// `class_tint` on the numbers: the colour word, the first tail vertex, the vertex count.
fn tint_from(tint: Option<u32>, start: usize, verts: usize) -> Option<([f32; 3], usize)> {
	let w = tint.filter(|_| start < verts)?;
	Some(([0, 8, 16].map(|s| (w >> s & 0xff) as f32 / 128.0), start))
}

#[derive(Default)]
pub struct Props {
	jobs: body64::body_jobs::Window,
	wardrobe: rac_engine::viewer::studio::Wardrobe,
	cast: rac_engine::viewer::studio::Casting,
	/// [P83 OWN-PAGE] The original pages of PS2 meshes whose detailed body has a page of another layout.
	plain: crate::plain_page::Plain,
	/// [P83 PAGE-WAIT] Detailed bodies held back until their pages are decoded.
	page_wait: Vec<crate::plain_page::Waiting>,
	/// Weapons whose pages are being read: (class, its page keys). They are drawn meanwhile, but not in a first picture.
	gear_wait: Vec<(u32, Vec<(u32, Option<u64>)>)>,
	p5_parents: HashMap<u32,u64>,
    p9_identity: HashMap<u32,u64>,
	skins: rac_engine::viewer::pose_cache::PoseSkins,
	level: u64,
	/// [R3W7] Generation of each class header taken (scene.rs `RamClass::rev`): a newer one is built again.
	taken: HashMap<u32, u32>,
	/// (class, the field it started waiting at).
	waiting: Vec<(Arc<RamClass>, u64)>,
	/// Classes built while a texture was missing: built again once every texture is there.
	late: Vec<Arc<RamClass>>,
	/// Class header -> the texture keys of its last build (a moved TEX0 word keeps the old texels until the new ones arrive).
	last_keys: HashMap<u32, Vec<u32>>,
	meshes: HashMap<u32, Mesh>,
	pub(crate) decoded: HashMap<u32, Arc<MobyClass>>,
	pub(crate) tex: rac_engine::viewer::gpu::plan64::Images,
	/// TEX0 word -> (texture key, texreq version the key's texels are from).
	ram_tex: HashMap<u64, (u32, u32)>,
	/// [P6b] TEX0 words whose key holds a pack's image (texreq_name.rs): the texels of GS memory no longer go in.
	repl_done: std::collections::HashSet<u64>,
	/// [P6c] Level-file moby texture keys whose pack image is still decoding (asked again each field in `refresh`).
	file_wait: std::collections::HashSet<u32>,
	/// [P6c] Level-file moby texture keys built with a pack image: the scene may have a slot for them already (the next `refresh` re-uploads it).
	file_push: Vec<u32>,
    fur_record: Option<u32>,
	slots: Vec<u32>,
	by_class: HashMap<u32, Vec<usize>>,
	/// Slots without a class (`give_back`).
	free: Vec<usize>,
	stale: bool,
	/// Bodies whose own pages are asked for already.
	expected: std::collections::HashSet<u64>,
	/// [b159 P11b-3] Classes built again with another mesh that have slots (a weapon change: one RAM buffer holds every held weapon):
	/// only their slots are made again (`frame`, `Gpu::replace_props`), not every slot of the level (60..98 ms).
	replace: Vec<u32>,
	logged: bool,
	/// [R3W9] Keeps the words of the drawn classes read (tex_guard.rs).
	guard: crate::tex_guard::Guard,
	/// [R3W14] The metal packets and their environment map as given to the engine (metal.rs).
	metal: crate::metal::Metal,
	/// [b13 W3] Class unit -> the model generation of its mesh in `decoded`.
	models: HashMap<u32, u32>,
	/// [b22 X, R3-18] The level file's textures (file_tex.rs) of the level classes built so far: the glow planes of their faces.
	lt: Option<Arc<crate::file_tex::LevelTex>>,
}

static PROPS: lease::Pool = lease::Pool::new();
/// [b13 W3] Class unit -> the model generation (`RamClass::model`) whose mesh the window draws (scene.rs leaves the packets of
/// every other class to the overlay: a class still waiting for its textures, a faceless one, a weapon not built yet).
/// [b14 R m1] With the level generation (`Reader::level`) the set belongs to: after a level change the old level's units are no
/// 'built' ones. [RV14 n3] Both under one lock, so a reader never pairs a new level with the old set.
static BUILT: Mutex<(u64, Option<HashMap<u32, u32>>)> = Mutex::new((0, None));

/// [b13 W3] The models the window draws, by class unit (a copy: the game thread reads it once a field).
pub fn built() -> (u64, HashMap<u32, u32>) {
	BUILT.lock().map(|b| (b.0, b.1.clone().unwrap_or_default())).unwrap_or_default()
}

fn set_built(unit: u32, model: Option<u32>) {
	let Ok(mut b) = BUILT.lock() else { return };
	let m = b.1.get_or_insert_with(HashMap::new);
	match model {
		Some(v) => m.insert(unit, v),
		None => m.remove(&unit),
	};
}

fn clear_built() {
	if let Ok(mut b) = BUILT.lock() {
		b.1 = None;
	}
}

/// A new level generation: its set starts empty, level and set change together.
fn new_built_level(level: u64) {
	if let Ok(mut b) = BUILT.lock() {
		*b = (level, None);
	}
}
static FIELD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static PACKET_FIELD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

pub fn note_field(f: u64, residual: bool) {
	FIELD.store(f.saturating_sub(crate::field_lag::mobies()), std::sync::atomic::Ordering::Relaxed);
	PACKET_FIELD.store(if residual { f } else { u64::MAX }, std::sync::atomic::Ordering::Relaxed);
}

/// [b76 SP] A pool growth places only the new slots (`Gpu::append_props`); RAC3_PROP_APPEND=0 = a full rebuild (build 75).
fn append_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_PROP_APPEND").map_or(true, |v| v != "0"))
}

pub(crate) fn textures_ready(c: &RamClass) -> bool {
	c.tex0.iter().all(|&t| texreq::get_versioned(t).is_some())
}

fn residual_at(s: &crate::native::NativeState, field: u64, submitted: impl FnOnce(u64) -> Option<Arc<[u64]>>) -> Option<Vec<u32>> {
	let (_, candidates) = s.residual.iter().rev().find(|(f, _)| *f == field)?;
	let runs = submitted(field)?;
	let ids: Vec<_> = candidates.iter().filter(|(_, keys)| keys.iter().any(|k| runs.binary_search(k).is_ok())).map(|(id, _)| *id).collect();
	(!ids.is_empty()).then_some(ids)
}

/// Streaming terrain replaces GPU slots but does not replace the game's
/// decoded object classes. Rebind their textures and meshes on the first
/// draw instead of discarding the set used to suppress duplicate GS draws.
pub(crate) fn rebind(level: u64) -> bool {
	let Some(mut guard) = PROPS.acquire() else { return false };
	if crate::p6b_moby::on() { return false; }
	let Some(p) = guard.slot().as_mut().filter(|p| p.level == level && !p.slots.is_empty()) else { return false };
	p.stale = true;
	p.jobs.changed();
	p.metal = Default::default();
	crate::fur::level_reset();
	rac_engine::viewer::gpu::menu_model::clear_menu_model();
	true
}

/// A new scene went into the renderer (take_world): every slot is gone.
pub fn reset() {
	prop_frame::clear();
	PROPS.reset();
	clear_built();
	rac_engine::viewer::gpu::menu_model::clear_menu_model(); // [b37 WX2] its texture slots were the old scene's
}

/// Publish the ready models before native_live enables the first overlay.
/// Waiting until frame() means that the very first overlay can still contain
/// a screen copy of the models we are about to draw. During landings the
/// ship and its moving exhaust then fight that copy in the depth test.
/// Use only the normal texture readiness rules. No pose or GPU submission
/// until the first actual native view, and no wait for missing textures.
fn allocate_slots(g: &mut Gpu, p: &mut Props, in_frame: bool) -> bool {
	p.tex.ensure_with(WHITE_KEY, || Texture { w: 1, h: 1, rgba: vec![MISSING] });
	add_textures(g, p, p.meshes.keys().copied(), in_frame);
	g.regrow_props_reserved(&p.slots, &p.meshes, p.cast.reserve_points(g.level))
}

/// Texture slots for the meshes of `classes` (one may stand there often), and the pages of the new ones for the second draw.
fn add_textures(g: &mut Gpu, p: &Props, classes: impl Iterator<Item = u32>, in_frame: bool) {
	use rac_engine::viewer::studio::body_page;
	let mut seen = std::collections::HashSet::new();
	let (mut keys, mut pages) = (Vec::new(), Vec::new());
	{
		let _s = rac_engine::viewer::profile::span("grow_keys");
		let overlap = in_frame && rac_engine::devtune::f32("cast_overlap", 0.) > 0.5;
		let mut offered = 0;
		for unit in classes.filter(|c| seen.insert(*c)) {
			let Some(m) = p.meshes.get(&unit) else { continue };
			if overlap && offered < 3 && m.positions.len() >= 16384
				&& p.wardrobe.fingerprint(unit) == 0
				&& let (Some(class), Some(&id)) = (p.decoded.get(&unit), p.p9_identity.get(&unit))
				&& g.offer_cast_geometry(unit, id, class)
			{
				offered += 1;
			}
			let own = body_page::paged(&m.uvs);
			let mut last = None;
			for &(k, f) in &m.faces {
				let at = (k & rac_formats::mobies::SLOT_MASK, own && body_page::face_on_page(&m.uvs, f));
				if last != Some(at) {
					last = Some(at);
					keys.push(at.0);
					pages.push((k & rac_formats::mobies::KEY_MASK, at.1));
				}
			}
		}
		keys.sort_unstable();
		keys.dedup();
		pages.sort_unstable();
		pages.dedup();
	}
	if in_frame {
		g.add_body_textures(&keys, &pages, &p.tex);
	} else {
		g.add_texture_slots(&keys, &p.tex);
		g.prepare_pages(&pages, &p.tex);
	}
}

pub fn prepare_models(g: &mut Gpu, shared: &crate::shared::Shared) {
	let models = shared.native.lock().ok().and_then(|s| {
		let (field, list) = s.mobies.back()?;
		(s.live && s.world_ok).then(|| (s.moby_level, s.moby_classes.clone(), *field, list.clone()))
	});
	let Some(mut guard) = PROPS.acquire() else { return };
	let Some((level, classes, field, list)) = models else { return };
	let mut p = Props { level, stale: true, ..Props::default() };
	new_built_level(level);
	crate::fur::level_reset();
	{ let _phase=rac_engine::viewer::profile::span("props_decode"); p.take(&classes, field, true, false, None); }
	p.settle(field, classes.len(), &list);
	if std::env::var_os("RAC3_LAYERS_LOG").is_some() {
		eprintln!("rac3: {} models ready before native handover at field {field}", p.meshes.len());
	}
	// Install the decoded base population before the upload ticket is acknowledged.
	// No camera selection here: visibility and LOD remain decisions of the real frame.
	p.grow(&list, &mut Default::default());
	if !p.slots.is_empty() {
		p.stale = !allocate_slots(g, &mut p, false);
	}
	*guard.slot() = Some(p);
}

/// The GPU keeps late prop slots, volume counts and glow until overwritten.
/// A packet gap or a mesh regrow must not project them into another view.
fn no_records(g: &mut Gpu) {
	retire::draws(g);
	if let Some(scene)=g.studio_dynamic() { scene.clear(); }
	prop_frame::clear();
	g.set_volumes_retail(&[], &[], false);
	crate::glow::moby::none(g);
}

/// Feeds this field's mobies to the engine (before `draw`).
pub(crate) fn frame(g: &mut Gpu, shared: &crate::shared::Shared, coll: Option<&rac_formats::physics::World>, shot: &mut crate::first_picture::Draw) {
	frame_inner(g, shared, coll, shot);
	g.finish_body_pages();
}

fn frame_inner(g: &mut Gpu, shared: &crate::shared::Shared, coll: Option<&rac_formats::physics::World>, shot: &mut crate::first_picture::Draw) {
	use std::borrow::Cow;
	let pin = if body64::enabled() { body64::field_owner::current() } else { None };
	let field = pin.as_ref().map_or_else(|| FIELD.load(std::sync::atomic::Ordering::Relaxed), |p| p.wanted);
	rac_engine::viewer::bgpool::note_scene_draw(field + crate::field_lag::mobies());
	// [b15 P, review m3] Every way out before `glow::mobies` drops the previous field's moby glow faces (the engine keeps them
	// otherwise: after a level change they would be tested against the new picture, during a regrow they stay at the old positions).
	let packets = PACKET_FIELD.load(std::sync::atomic::Ordering::Relaxed);
	let Some(((level, classes, list), residual, exact)) = shared.native.lock().ok().and_then(|s| {
		if let Some(p) = &pin && p.epoch.live() {
			return Some(((s.moby_level, Cow::Borrowed(p.classes.as_slice()), p.records.clone()), p.residual.clone(), p.sample == p.wanted));
		}
		let (level, classes, list) = s.mobies_at(field)?;
		Some(((level, Cow::Owned(classes), list), residual_at(&s, packets, rac_engine::gsfull::orphan::submitted_at), s.mobies.iter().rev().any(|m| m.0 == field)))
	}) else { return no_records(g) };
	let list = crate::smooth::mobies(shared, field, list); // [b16 O3b] frame smoothing: blended with the field before (smooth.rs)
	// [b37 WX2] The menu model's record is drawn over the menu (wx2_menu.rs), never as a world moby.
	let menu = list.iter().any(crate::wx2_menu::is_menu);
	let list = if menu { Arc::new(list.iter().filter(|m| !crate::wx2_menu::is_menu(m)).cloned().collect::<Vec<_>>()) } else { list };
	shot.begin(g.fog_film);
	let Some(mut guard) = PROPS.acquire() else { return no_records(g) };
	let stamp = guard.stamp();
	let p = guard.slot().get_or_insert_with(Props::default);
	if p.level != level {
		prop_frame::clear();
		*p = Props { level, stale: true, ..Props::default() };
		new_built_level(level);
		crate::glow::moby::none(g);
		crate::fur::level_reset(); // [b19 M]
	}
	let eye = shot::eye(g, shot.slots);
	body64::body_jobs::service(g, p, pin.as_ref(), &list, eye, shot.slots, stamp);
	p.guard.field(field, &classes, &list);
	{
		let _phase=rac_engine::viewer::profile::span("props_decode");
		let selected=pin.as_ref().filter(|pin|pin.epoch.live()).map(|_|list.as_slice());
		p.take(&classes, field, p.slots.is_empty() || crate::first_picture::waits(), g.fog_film, selected);
	}
	p.settle(field, classes.len(), &list);
	if g.fog_film && !p.page_wait.is_empty() { p.prepare_shells(&list); }
	if rac_engine::texcensus::on() { crate::tex_census::objects(field, p, &list); }
	// Update resident slots first. A new slot built below sees the
    // finished image directly and cannot upload the same image twice.
    { let _phase=rac_engine::viewer::profile::span("props_refresh"); p.refresh(g, &list); }
    let prep = rac_engine::viewer::profile::span("props_grow");
    let clock = crate::studio::track(g, field, &list);
	let detailed = crate::studio::choose(&mut p.cast,g,&list,eye);
	if pin.is_some() { p.jobs.choices(&p.cast, &list); }
	let ready = shot.check && exact && residual.is_none() && detailed.is_some() && p.visible_ready(&list, eye);
	// The helmet's glass, a record of its own behind the helmet's (visor.rs).
	let plain = detailed.as_deref().unwrap_or(&list);
	let worn = crate::visor::wear(plain, p.wardrobe.look(), |k| p.decoded.contains_key(&k));
	let at = p.slots.len();
	let mut recast = p.give_back();
	let full = worn.as_deref().unwrap_or(plain);
	let staged = p.stage(shot, ready, full);
	let grew = p.grow(staged.as_deref().unwrap_or(full), &mut recast);
	// [b159 P11b-3] Classes with another mesh first (the append below reads the class faces): their slots get the new vertices and the
	// draws are laid out again. Refused (no room left, a missing texture) = the full rebuild below, with a line in the log.
	let replace = std::mem::take(&mut p.replace);
	let new_bodies = p.stale || grew || !replace.is_empty() || !recast.is_empty();
	if new_bodies {
		if rac_engine::viewer::gpu::plan64::why::on() {
			for &k in p.slots[at..].iter().chain(&replace).chain(recast.values()) { p.jobs.miss(field, k); }
		}
		p.jobs.changed();
	}
	place_slots(g, p, field, at, grew, replace, recast);
	finish_frame(g, shared, coll, shot, p, field, menu, &list, residual, plain, worn.as_deref(),
		ready, clock, eye, new_bodies, prep);
}

fn place_slots(g: &mut Gpu, p: &mut Props, field: u64, at: usize, grew: bool, replace: Vec<u32>,
	recast: std::collections::BTreeMap<usize, u32>) {
	if !p.stale && !replace.is_empty() {
		add_textures(g, p, replace.iter().copied(), true);
		if !g.replace_props(&replace, &p.meshes) {
			eprintln!("rac3: native: field {field}: classes {replace:x?} not replaced in place, every prop slot is built again");
			p.stale = true;
		}
	}
	// Places of detailed bodies that changed hands: the other slots stay as they are.
	if !p.stale && !recast.is_empty() {
		add_textures(g, p, recast.values().copied(), true);
		let moves: Vec<(usize, u32)> = recast.into_iter().collect();
		if !g.recast_props(&moves, &p.meshes) {
			eprintln!("rac3: native: field {field}: {} slots not given to others in place, every prop slot is built again", moves.len());
			p.stale = true;
		}
	}
	// [b76 SP] New slots after the old ones: placed by the engine's append (R&C2 props.rs `sync`), the other slots keep their
	// vertices and indices; a full rebuild only on a pending one (a class mesh changed, a level / chunk change), for the first
	// slots of the level, or when the engine cannot append. RAC3_PROP_APPEND=0 = build 75 (a full rebuild on every growth).
	if grew && !p.stale && at > 0 && append_on() {
		let new = p.slots[at..].to_vec();
		add_textures(g, p, new.iter().copied(), true);
		let order: Vec<usize> = (0..p.slots.len()).collect();
		p.stale = !g.append_props(at, &new, &p.meshes, &order);
	} else if grew {
		p.stale = true;
	}
}

fn finish_frame(g: &mut Gpu, shared: &crate::shared::Shared, coll: Option<&rac_formats::physics::World>,
	shot: &mut crate::first_picture::Draw, p: &mut Props, field: u64, menu: bool, list: &[MobyRec],
	residual: Option<Vec<u32>>, plain: &[MobyRec], worn: Option<&[MobyRec]>, ready: bool,
	clock: f64, eye: Option<[f32; 3]>, new_bodies: bool, prep: rac_engine::viewer::profile::Span) {
	// A draw can supply the last missing texture. Build the mesh now but
	// never place it twice in the field that still contains its packets.
	let filtered = residual.map(|ids| {
		let rest = list.iter().zip(plain).filter(|(src,_)| !ids.contains(&src.class)).map(|(_,m)|m.clone()).collect::<Vec<_>>();
		crate::visor::wear(&rest, p.wardrobe.look(), |k| p.decoded.contains_key(&k)).unwrap_or(rest)
	});
	let display=filtered.as_deref().or(worn).unwrap_or(plain);
	if p.stale && !p.slots.is_empty() {
		if !allocate_slots(g, p, true) {
			return no_records(g);
		}
		p.stale = false;
		if !p.logged {
			p.logged = true;
			eprintln!("rac3: native: {} moby classes in {} prop slots, {} GS textures ({} records this field)", p.meshes.len(), p.slots.len(), p.ram_tex.len(), list.len());
		}
	}
	if p.stale {
		return no_records(g);
	}
	drop(prep);

	let fx = rac_engine::viewer::profile::span("props_follow");
    let mc = crate::wx2_menu::MENU_CLASS;
	let menu_built = p.meshes.get(&mc).zip(p.decoded.get(&mc)).map(|(m, d)| (Arc::as_ptr(d) as u64 ^ p.level << 48, m, &p.tex));
	crate::wx2_menu::frame(g, field, menu, menu_built); // [b37 WX2]
	{let _span=rac_engine::viewer::profile::span("follow_metal"); p.metal.field(g,&p.decoded,&p.tex,field);}
	// [b19 M] fur on Ratchet: the hero unit drawn this field is the fur prop (fur.rs); the engine rebuilds the batch on a change only.
	rac_engine::furspec::set_late_prop(true); // the scene is built before the classes: its empty marker fur gives way (engine furspec.rs)
	// Ratchet's own record (the moby table's first, ground::record), across
    // temporary invisibility; without a table the lowest seen. A list of the
    // level before, drawn during a travel, once left a lower one here for good. A death animation can hide it for many fields.
    // Never switch its shell buffers to an unrelated pickup or enemy.
    let first=crate::ground::record(None);
    if let Some(record)=list.iter().filter(|m|m.class==m.hdr).map(|m|m.addr).min()
        && first.map_or(p.fur_record.is_none_or(|old|record<=old),|f|f==record) {
        let _span=rac_engine::viewer::profile::span("follow_fur");
        p.fur_record=Some(record);
        crate::fur::follow(list);
        g.fur_prop_follow(&p.meshes,&p.tex);
    }
	crate::ground::frame(g, p.level, field, list, |m| p.decoded.get(&m.class).map(|c| c.bsphere[3] * m.scale / c.scale.max(1e-6))); // [b19 S] Snow & sand sources (ground.rs)
	crate::water_touch::frame(g, field, list, |m| p.decoded.get(&m.class).map(|c| c.bsphere[3] * m.scale / c.scale.max(1e-6)));
	// Use the ground tracker's current base record. Passing None here skipped
	// the trail entirely and let carried items bend grass independently.
	crate::veg::field(g, coll, crate::ground::hero(), list.iter());
	drop(fx);
    let pose=rac_engine::viewer::profile::span("props_build");
    let mut frame = prop_frame::Frame::take(p, display, clock);
    g.planting_field(field,&p.tex);
    shot.ready = ready;
    let shot=rac_engine::viewer::studio::snapshot::Snapshot::begin(field);
    if let Some(s)=&shot {if let Err(e)=frame.capture_palettes(s){eprintln!("palette capture: {e}");}}
    crate::moby_liquids::map_draws(g, display);
    frame.send_pose(g,p,display,eye,new_bodies);
    drop(pose);
    skin_and_trace(g, shared, &mut frame, p, display, eye, shot.is_some());
    if let Some(s)=shot {if let Err(e)=frame.capture(s,g,p,display){eprintln!("instance capture: {e}");}}
	// [R3W16] The game's shadow volumes (shadows.rs); the casters' own slots are drawn after them, as R&C2's deferred list.
	let casters = crate::shadows::sample(shared, field, crate::smooth::fraction());
	let late = frame.late(&casters.1);
	g.set_volumes_retail(&casters.0, late, false);
	if crate::shadows::log_field(field) {
		let gfx = rac_engine::gfx::graphics();
		eprintln!("rac3: shadows: field {field}: {} casters, {} prims, owners {:x?}, late {late:?}, engine {:?}, enhanced {} sun shadows {}", casters.0.len(), casters.0.iter().map(|c| c.prims.len()).sum::<usize>(), casters.1, g.volume_state(), gfx.enhanced(), gfx.shadows);
	}
	frame.recycle();
}

fn skin_and_trace(g: &mut Gpu, shared: &crate::shared::Shared, frame: &mut prop_frame::Frame,
	p: &mut Props, display: &[MobyRec], eye: Option<[f32; 3]>, capturing: bool) {
	use std::sync::atomic::Ordering::Relaxed;
	let cleared = {
		let _phase = rac_engine::viewer::profile::span("props_skin");
		g.lean_ready();
		let trace = if !shared.quit.load(Relaxed) && !shared.quit_req.load(Relaxed) && !shared.over.load(Relaxed)
			&& rac_engine::devtune::f32("ray_side", 0.) > 0.5 && rac_engine::viewer::studio::active(g.level)
		{
			g.studio_dynamic()
		} else {
			None
		};
		let cleared = frame.skin_scene(&mut p.skins, trace);
		g.lean_bodies(p.skins.lean());
		cleared
	};
	let frame: &prop_frame::Frame = frame;
	let p: &Props = p;
	let select = rac_engine::viewer::profile::span("props_trace");
	let rows = frame.trace_rows(g, p, display, eye, cleared);
	let owner = |g: &mut Gpu| {
		// In serial mode this still covers the entire append. In parallel
		// mode the engine reports the append and the join separately.
		drop(select);
		let (props, fx_posed) = (&frame.props, &frame.fx_posed);
		// Clank's eyes and the moby lamps feed the retail glow.
		crate::glow::mobies(g, p.level, &p.decoded, &p.ram_tex, p.lt.as_deref(), props, fx_posed);
		g.set_props(Some(props), &HashMap::new(), fx_posed, &frame.tokens, &[], &[], &[], &frame.centres, &frame.radii);
	};
	if let Some(rows) = rows {
		let allow = !capturing && !shared.quit.load(Relaxed) && !shared.quit_req.load(Relaxed) && !shared.over.load(Relaxed);
		g.trace_beside(allow, move |trace, beside| rows.append(trace, beside), owner);
	} else {
		owner(g);
	}
}

impl Props {
	/// Is a class or a picture still on its way (tex_census.rs)?
	pub(crate) fn waits(&self) -> bool {
		!self.waiting.is_empty() || !self.file_wait.is_empty() || !self.page_wait.is_empty()
	}

	/// Classes not taken yet start waiting for their textures; a waiting class whose textures arrived (or waited TEX_WAIT redraws)
	/// becomes a mesh.
	/// While one plays (`all` false) no second body is made in a picture that spent `decode_ms` on them: the others keep waiting (the game's
	/// picture shows them so long). Several bodies coming into view at once held a picture for 20 to 110 ms.
	fn take(&mut self, classes: &[Arc<RamClass>], field: u64, all: bool, film: bool, selected: Option<&[MobyRec]>) {
		let clock = std::time::Instant::now();
		let room = rac_engine::devtune::f32("decode_ms", 0.);
		let mut made = 0;
		let full = |made: usize| !all && made > 0 && room > 0. && clock.elapsed().as_secs_f32() * 1000. > room;
		let mut new = false;
		for c in classes {
			// A later field can already have decoded a unit with no draw in this picture.
			if !all && !film && c.hdr != crate::wx2_menu::MENU_CLASS && !self.taken.contains_key(&c.hdr)
				&& selected.is_some_and(|list| !list.iter().any(|m|m.class==c.hdr))
				&& self.jobs.preparing(c) && textures_ready(c) {
				new = true;
				continue;
			}
			if self.taken.insert(c.hdr, c.rev) == Some(c.rev) {
				continue;
			}
			new = true;
			self.jobs.changed();
			// [b13 W3] Other contents under the same header (a weapon switch: one buffer for every weapon): the old mesh is not
			// drawn any more, the overlay draws the new model until its own mesh is built (no stale gun).
			if self.models.get(&c.hdr).is_some_and(|&m| m != c.model) {
				self.decoded.remove(&c.hdr);
				self.models.remove(&c.hdr);
				// [b14 R m3] The old weapon's texture keys are no fallback for the new one's missing textures.
				self.last_keys.remove(&c.hdr);
				self.cast.hold(crate::studio::alias(c.hdr), true); // [P90] nor is its detailed body drawn before the new one is built
				self.page_wait.retain(|w| w.0 != crate::studio::alias(c.hdr));
				set_built(c.hdr, None);
			}
			// [R3W8] Read at the moby program's draws only (R&C2 scene.rs MOBY_PROG): `want` read the word after the field, when the
			// VRAM ring held other texels there.
			for &t in &c.tex0 {
				texreq::want_prog(t, MOBY_PROG);
			}
			if rac_engine::devtune::f32("body_ahead", 1.) > 0.5 {
				let id = rac_engine::viewer::studio::visual_identity(&c.class);
				if self.expected.insert(id) {
					if film && rac_engine::viewer::studio::ahead::shot::pages() {
						rac_engine::texpack::body_mat::expect(id);
					} else {
						rac_engine::gsfull::texreq_name::expect(id);
					}
				}
			}
			self.waiting.retain(|(w, _)| w.hdr != c.hdr);
			self.late.retain(|w| w.hdr != c.hdr);
			// An outfit supplies a complete validated mesh and independent local
			// maps. It never uses the original body textures. On load failure
			// keep the normal texture wait and the existing fallback.
			if c.class.mesh.name.starts_with("costume/") && !textures_ready(c) && self.build(c, true) {
				self.jobs.miss(field, c.hdr);
				continue;
			}
			self.waiting.push((c.clone(), field));
		}
		let ready = textures_ready;
		let waiting = std::mem::take(&mut self.waiting);
		for (c, since) in waiting {
			let ok = ready(&c);
			// Preloading may see the game thread a few fields ahead of the renderer.
			if !ok && field.saturating_sub(since) < TEX_WAIT {
				self.waiting.push((c, since));
				continue;
			}
			// [b21 T, R3-16] Textures still missing after the wait: the class stays with the overlay (the PS2 picture of it, textured;
			// scene.rs leaves the packets of a class not built to it) unless the missing ones are a sliver of its faces (tex_wait.rs);
			// `late` builds it once they are all there. Before build 21 it was built at once in flat MISSING grey.
			let native = ok || self.few_missing(&c);
			if native {
				if full(made) {
					self.waiting.push((c, since));
					continue;
				}
				made += 1;
				self.jobs.miss(field, c.hdr);
				self.build(&c, false);
			}
			if !ok {
				if std::env::var_os("RAC3_LOG").is_some() {
					let miss = c.tex0.iter().filter(|&&t| texreq::get_versioned(t).is_none()).count();
					let how = if native { "built" } else { "left to the overlay" };
					eprintln!("rac3: native: moby class {:#x} {how} after {} fields without {miss} of {} textures", c.hdr, field.saturating_sub(since), c.tex0.len());
				}
				self.late.push(c);
			}
		}
		let late = std::mem::take(&mut self.late);
		for c in late {
			if ready(&c) && !full(made) {
				made += 1;
				self.jobs.miss(field, c.hdr);
				self.build(&c, false);
			} else {
				self.late.push(c);
			}
		}
		if new {
			// Uploads over a word a class draws are re-read (texreq `active`).
			texreq::set_in_use(classes.iter().flat_map(|c| c.tex0.iter().copied()));
		}
	}

	/// [R3W8] GS textures whose texels changed in VRAM since their key was made (texreq version): new texels under the same key,
	/// the engine re-uploads its slots in place (R&C2 props.rs `refresh_ram_textures`).
	fn refresh(&mut self, g: &mut Gpu, list: &[MobyRec]) {
		let mut changed = Vec::new();
		let packs = crate::p6b_moby::on();
        let batch = repaint::enabled();
        let mut pending = Vec::new();
        for (&t0, e) in self.ram_tex.iter_mut() {
			let fresh = texreq::get_versioned(t0).filter(|x| x.1 != e.1);
			if fresh.is_some() {
				self.plain.renew(t0); // [P89 PAINT]
			}
			// [P6b] A texture the pack has an image for takes it (also once its file is decoded, without new texels from GS memory).
			if fresh.is_some() || (packs && !self.repl_done.contains(&t0)) {
				if let crate::p6b_moby::Swap::Done(mut r) = crate::p6b_moby::swap(t0) {
					if batch {
                        if let Some((_, ver)) = &fresh { e.1 = *ver; }
                        pending.push(repaint::Swap { key: e.0, source: fresh.map(|f| f.0), image: r, ram: true });
                        self.repl_done.insert(t0);
                        continue;
                    }
                    if let Some((tx, _)) = fresh.as_ref() {
						veil::keep(e.0, tx, &mut r);
					} else if let Some(old) = self.tex.get(&e.0) {
						veil::keep(e.0, old, &mut r); // the game's own texels until now
					}
					if let Some((_, ver)) = fresh {
						e.1 = ver;
					}
					rac_engine::viewer::gpu::register_runtime_chain(e.0, None);
					if self.repl_done.contains(&t0) && self.tex.get(&e.0).is_some_and(|old|
                        old.w==r.w && old.h==r.h && old.rgba==r.rgba) {continue;}
                    self.tex.insert(e.0, r);
					self.repl_done.insert(t0);
					changed.push(e.0);
					continue;
				}
			}
			let Some((tx, ver)) = fresh else { continue };
			e.1 = ver;
			self.repl_done.remove(&t0);
            if batch {
                g.winner_animated_frame(e.0);
                if repaint::game(e.0, t0, &tx, &mut self.tex) { changed.push(e.0); }
                continue;
            }
            self.tex.share(e.0, tx);
			ram_chain(e.0, t0, &self.tex[&e.0]);
            // Only refreshed GS content, never an asynchronously decoded pack.
            g.winner_animated_frame(e.0);
			changed.push(e.0);
		}
		// [P6c] Level-file moby textures whose pack file finished decoding.
		let live = batch && rac_engine::devtune::f32("paint_live", 0.) > 0.5;
		if live && !self.file_wait.is_empty() {
			let _span = rac_engine::viewer::profile::span("paint_files");
			for (key, image) in rac_engine::gsfull::layer_repl::level_batch(self.file_wait.iter().copied()) {
				pending.push(repaint::Swap { key, source: None, image, ram: false });
				self.file_wait.remove(&key);
			}
		} else {
			for k in self.file_wait.iter().copied().collect::<Vec<_>>() {
				if let crate::p6b_moby::Swap::Done(mut r) = crate::p6b_moby::swap_key(k) {
					if batch {
						pending.push(repaint::Swap { key: k, source: None, image: r, ram: false });
						self.file_wait.remove(&k);
						continue;
					}
					if let Some(old) = self.tex.get(&k) {
						veil::keep(k, old, &mut r); // the level's own texels until now
					}
					self.file_wait.remove(&k);
					self.tex.insert(k, r);
					changed.push(k);
				}
			}
		}
		{
			let _span = (live && !pending.is_empty()).then(|| rac_engine::viewer::profile::span("paint_swap"));
			repaint::finish(pending, &mut self.tex, &mut changed);
		}
		{
			let _span = live.then(|| rac_engine::viewer::profile::span("paint_pages"));
			self.plain.refresh(&mut self.tex, &mut changed); // [P83 OWN-PAGE]
		}
		self.bare_bodies();
		self.release_pages(list);
		changed.append(&mut self.file_push);
        changed.sort_unstable();
        changed.dedup();
		g.replace_body_textures(&changed, &self.tex);
	}

	/// [P89 PAINT] Detailed bodies without a page for the game's texture step back, those with one again come forward.
	fn bare_bodies(&mut self) {
		for (alias, bare) in self.plain.bodies() {
            self.jobs.changed();
			self.cast.bare(alias, bare);
		}
	}

	/// [P83 PAGE-WAIT] Is a pack's image for one of these texture keys still being decoded?
	fn pages_open(&self, keys: &[(u32, Option<u64>)]) -> bool {
		keys.iter().any(|&(k, t)| {
			self.plain.open(k)
				|| self.file_wait.contains(&k)
				|| t.is_some_and(|t| crate::p6b_moby::on() && !self.repl_done.contains(&t) && matches!(crate::p6b_moby::swap(t), crate::p6b_moby::Swap::Pending))
		})
	}

	/// Each field: the detailed bodies whose pages are all there now may be drawn. Of those the game draws now (as the PS2 body) one a picture:
	/// each takes 5 to 20 ms to put in, and the pages of a whole group arrive together. RAC_TUNE release_one=0: all at once.
	fn release_pages(&mut self, list: &[MobyRec]) {
		if self.page_wait.is_empty() {
			return;
		}
		let one = rac_engine::devtune::f32("release_one", 1.) > 0.5 && !crate::first_picture::waits();
		let shown: std::collections::HashSet<u32> = if one { list.iter().map(|m| crate::studio::alias(m.class)).collect() } else { Default::default() };
		let mut came = false;
		for (alias, keys, left) in std::mem::take(&mut self.page_wait) {
			let seen = shown.contains(&alias);
			if left > 0 && (seen && came || self.pages_open(&keys)) {
				self.page_wait.push((alias, keys, left - 1));
			} else {
				came |= seen;
				if left == 0 {
					eprintln!("studio: body {alias:#x}: a page did not arrive in time, drawn without it");
				}
				self.cast.hold(alias, false);
				self.jobs.changed();
			}
		}
	}

	/// [b21 T] Are the faces of `c` without any texture (no GS texture, no earlier build's key) few enough to build it now?
	fn few_missing(&self, c: &RamClass) -> bool {
		if c.file {
			return true; // [b22 X] the level file's textures are all there
		}
		let last = self.last_keys.get(&c.hdr);
		let missing: Vec<bool> = c.tex0.iter().enumerate().map(|(i, &t)| texreq::get_versioned(t).is_none() && last.and_then(|l| l.get(i)).is_none_or(|&k| k == WHITE_KEY)).collect();
		let slots = c.class.mesh.faces.iter().map(|f| f.0 & 0xffff).filter(|&s| s != FLAT_SLOT).map(|s| s.wrapping_sub(GADGET_TEXTURE_BASE) as usize);
		crate::tex_wait::go_native(slots, &missing)
	}

	fn build(&mut self, c: &RamClass, require_local: bool) -> bool {
		let _whole = rac_engine::viewer::profile::span("body_decode");
		let slots = rac_engine::viewer::profile::span("body_slots");
		self.jobs.changed();
		let mut keys = Vec::with_capacity(c.tex0.len());
		let last = self.last_keys.get(&c.hdr).cloned().unwrap_or_default();
		for (i, &t) in c.tex0.iter().enumerate() {
			let k = match texreq::get_versioned(t) {
				Some((tx, ver)) => {
					let n = self.ram_tex.len() as u32 + 1;
					let k = self.ram_tex.entry(t).or_insert((RAM_GROUP << 16 | n.min(0xffff), ver)).0;
					let mut kc = k_code(t);
					if !self.tex.contains_key(&k) {
						let l0 = tx.clone();
						match crate::p6b_moby::swap(t) {
							crate::p6b_moby::Swap::Done(mut r) => {
								veil::keep(k, &l0, &mut r);
								// [P6b] The pack's image (any size; the original's mip chain does not fit it).
								rac_engine::viewer::gpu::register_runtime_chain(k, None);
								self.tex.insert(k, r);
								self.repl_done.insert(t);
							}
							_ => {
								ram_chain(k, t, &l0);
								self.tex.share(k, l0);
							}
						}
					}
					if self.repl_done.contains(&t) {
						kc = 0;
					}
					if crate::addrs_moby::BOOT_DATA.contains(&c.hdr) && std::env::var_os("RAC3_PXLOG").is_some() {
						let kl = texreq_mips::regs(t).map(|r| texreq_mips::k_l(r[0]));
						let ch = texreq_mips::chain(t).map(|c| c.iter().map(|m| (m.w, m.h)).collect::<Vec<_>>());
						eprintln!("px: weapon hdr {:#x} tex0 {t:#x} {}x{} kl {kl:?} kcode {kc} chain {ch:?}", c.hdr, tx.w, tx.h);
					}
					// A GS texture with mip levels draws with its TEX1 K code (R&C2 props.rs `take_ram_classes`).
					k | kc << rac_formats::mobies::K_CODE_SHIFT
				}
				None => last.get(i).copied().unwrap_or(WHITE_KEY),
			};
			keys.push(k);
		}
		self.last_keys.insert(c.hdr, keys.clone());
		if c.level_tex.is_some() {
			self.lt.clone_from(&c.level_tex);
		}
		drop(slots);
		let faces = rac_engine::viewer::profile::span("body_faces");
		let mut cl = (*c.class).clone();
		for f in &mut cl.mesh.faces {
			let s = f.0 & 0xffff;
			let k = if s == FLAT_SLOT {
				WHITE_KEY
			} else if c.file {
				// [b22 X, R3-18] A level class: the face already holds its level texture key (group 1); the texels come from the level.
				let k = f.0 & rac_formats::mobies::KEY_MASK;
				if let (Some(lt), false) = (&c.level_tex, self.tex.contains_key(&k)) {
					if let Some(t) = lt.tex.get(&k) {
						// [P6c] The pack's image for the level texture (any size); still decoding: the level's texels, asked again in `refresh`.
						let sw = crate::p6b_moby::swap_key(k);
						if std::env::var("RAC_TEXPACK_DBG").is_ok_and(|v| v == "1") {
							eprintln!("p6c: level moby texture {k:#x} of class {:#x}: pack {}", c.hdr, match sw { crate::p6b_moby::Swap::None => "none", crate::p6b_moby::Swap::Pending => "pending", crate::p6b_moby::Swap::Done(_) => "done" });
						}
						let r = match sw {
							crate::p6b_moby::Swap::Done(mut r) => {
								veil::keep(k, t, &mut r);
								self.file_push.push(k);
								r
							}
							s => {
								self.file_wait.extend(matches!(s, crate::p6b_moby::Swap::Pending).then_some(k));
								Texture { w: t.w, h: t.h, rgba: t.rgba.clone() }
							}
						};
						self.tex.insert(k, r);
					}
				}
				k
			} else {
				keys.get(s.wrapping_sub(GADGET_TEXTURE_BASE) as usize).copied().unwrap_or(WHITE_KEY)
			};
			f.0 = f.0 & 0xf << 24 | k;
		}
		drop(faces);
		if !self.finish_class(c, cl, &last, require_local, false) { return false }
		set_built(c.hdr, Some(c.model));
		true
	}

	fn finish_class(&mut self, c: &RamClass, mut cl: MobyClass, last: &[u32], require_local: bool, private: bool) -> bool {
		if cl.mesh.faces.is_empty() {
			return false;
		}
        let pick = rac_engine::viewer::profile::span("body_select");
        let (root,part)=crate::moby_parts::split(c.hdr);
        let identity=rac_engine::viewer::studio::visual_identity(&cl);
        let previous=self.p9_identity.insert(c.hdr,identity);
        self.p9_identity.insert(crate::studio::alias(c.hdr),identity);
        if part.is_none() {
            self.p5_parents.insert(root,identity);
        } else if let Some(h)=self.p5_parents.get(&root) {
            if identity==0xe5865b156c83f68b || rac_engine::viewer::studio::approved(identity) {cl.mesh.name=format!("p5-parent/{h:016x}");}
        }
        self.plain.wear(c.hdr, identity); // [P89 PAINT]
        let equipped=!cl.mesh.name.starts_with("costume/") && rac_engine::viewer::studio::equipment(&mut cl);
        if equipped {
            crate::upgrade::attachments::held_mount(root, part, identity, &mut cl.mesh);
        }
        let local = !equipped && crate::studio::wear(&mut self.wardrobe, c.hdr, &mut cl, &mut self.tex);
        if require_local && !local { return false; }
		drop(pick);
		let page = rac_engine::viewer::profile::span("body_pages");
		let alias=crate::studio::alias(c.hdr);
		let of: HashMap<u32, u64> = c.tex0.iter().filter_map(|t| self.ram_tex.get(t).map(|e| (e.0, *t))).collect();
		let level = c.level_tex.as_ref();
		let texels = |k: u32| level.and_then(|l| l.tex.get(&k)).map(|t| Texture { w: t.w, h: t.h, rgba: t.rgba.clone() });
		if equipped {
			if private && !body64::body_jobs::page_fits(identity, &cl.mesh) { return false }
			self.plain.give(crate::plain_page::Set::Body(identity), &mut cl.mesh, &of, texels, &mut self.tex); // [P83 BODY-PAGES] weapons, Clank's arms
			let keys = crate::plain_page::keys(&cl.mesh, &of);
			self.gear_wait.retain(|w| w.0 != c.hdr);
			if self.pages_open(&keys) { self.gear_wait.push((c.hdr, keys)); }
		}
		let mut high = None;
		let form = if equipped { None } else {
			let _span = rac_engine::viewer::profile::span("body_form");
			crate::studio::form(&mut self.cast, c.hdr, &mut cl)
		};
		if let Some(mut model) = form {
			self.plain.forget(alias, identity); // [P91]
			if self.cast.own_page(alias) {
				self.plain.watch(identity, alias); // [P89 PAINT]
			}
			if private && !body64::body_jobs::page_fits(identity, &model.mesh) { return false }
			self.plain.give(crate::plain_page::Set::Body(identity), &mut model.mesh, &of, texels, &mut self.tex); // [P83 BODY-PAGES]
			if !self.cast.own_page(alias) {
				self.plain.give_calm(identity, &mut model.mesh, &of, texels, &mut self.tex);
			}
			self.bare_bodies();
			// [P83 PAGE-WAIT] Never the new mesh with the game's page on it: until its pages are decoded the PS2 body stays.
			self.page_wait.retain(|w| w.0 != alias);
			if self.cast.own_page(alias) {
				let keys = crate::plain_page::keys(&model.mesh, &of);
				if self.pages_open(&keys) {
					self.cast.hold(alias, true);
					self.page_wait.push((alias, keys, crate::plain_page::PAGE_WAIT));
				}
			}
			match crate::visor::make(alias, identity, &model, &mut self.tex) {
				Some((key, glass)) => {
					self.meshes.insert(key, glass.mesh.clone());
					self.decoded.insert(key, Arc::new(glass));
					self.replaced(key);
				}
				None => { crate::visor::key(alias).and_then(|k| self.decoded.remove(&k)); } // another body under this header
			}
			high = Some(model);
			// [P83 OWN-PAGE] From farther away the PS2 mesh is drawn: with its original page when the new one has another layout.
			if self.cast.own_page(alias) {
				self.plain.give(crate::plain_page::Set::Under, &mut cl.mesh, &of, texels, &mut self.tex);
			}
		}
		drop(page);
		let _install = rac_engine::viewer::profile::span("body_install_cpu");
		crate::door_pane::add_tips(&mut cl, &self.tex);
		self.install(c, last, cl, high, !private && previous == Some(identity) && !local && !c.file);
		self.models.insert(c.hdr, c.model);
		true
	}

	fn install(&mut self, c: &RamClass, last: &[u32], cl: MobyClass, high: Option<MobyClass>, candidate: bool) {
		let alias = crate::studio::alias(c.hdr);
		let kept = candidate
			&& rac_engine::devtune::f32("class_kept", 1.) > 0.5
			&& self.keep(c, last, &cl, high.as_ref());
		if !kept {
			if let Some(model) = high {
				self.meshes.insert(alias, model.mesh.clone());
				self.decoded.insert(alias, Arc::new(model));
			}
			self.replaced(alias);
			self.meshes.insert(c.hdr, cl.mesh.clone());
			self.decoded.insert(c.hdr, Arc::new(cl));
			self.replaced(c.hdr);
		}
	}

	/// [b159 P11b-3] The mesh of `class` is another one now: its slots, if it has any, are made again.
	fn replaced(&mut self, class: u32) {
		if self.by_class.contains_key(&class) && !self.replace.contains(&class) {
			self.replace.push(class);
		}
	}

	/// The slots of the detailed bodies' places that went back (engine casting/places.rs) belong to nobody now.
	fn give_back(&mut self) -> std::collections::BTreeMap<usize, u32> {
		let mut out = std::collections::BTreeMap::new();
		for (alias, n) in self.cast.returned() {
			let Some(have) = self.by_class.get_mut(&alias) else { continue };
			for s in have.split_off(have.len().saturating_sub(n)) {
				self.slots[s] = crate::studio::NOBODY;
				self.free.push(s);
				out.insert(s, crate::studio::NOBODY);
			}
		}
		out
	}

	/// More slots for classes drawn more often than the pool has, put after the old ones (`frame` places them with the engine's
	/// `append_props`, a full rebuild only when that cannot be done). True when slots were added.
	/// [b76 SP] Before: every growth set `stale` = `regrow_props` rebuilt every slot on the render thread (22-28 ms redraws, cause
	/// "load", for seconds after a level arrival while new classes came into view; runs b76SP_w2 / a2).
	/// `recast`: free slots (studio::NOBODY) that get a class here instead of a new slot.
	fn grow(&mut self, list: &[MobyRec], recast: &mut std::collections::BTreeMap<usize, u32>) -> bool {
		let mut need: HashMap<u32, usize> = HashMap::new();
		for m in list.iter().filter(|m| self.meshes.contains_key(&m.class)) {
			*need.entry(m.class).or_default() += 1;
		}
		self.grow_counts(need, recast)
	}

	fn grow_counts(&mut self, need: HashMap<u32, usize>, recast: &mut std::collections::BTreeMap<usize, u32>) -> bool {
		let mut add: Vec<(u32, usize)> = need.into_iter().filter_map(|(c, n)| {
			let have = self.by_class.get(&c).map_or(0, |v| v.len());
			(n > have).then(|| (c, if self.cast.has(c) { n - have } else { n + n / 4 + 1 - have }))
		}).collect();
		add.sort_unstable();
		let mut grew = false;
		for (c, k) in add {
			for _ in 0..k {
				if let Some(s) = self.free.pop() {
					self.by_class.entry(c).or_default().push(s);
					self.slots[s] = c;
					recast.insert(s, c);
					continue;
				}
				grew = true;
				self.by_class.entry(c).or_default().push(self.slots.len());
				self.slots.push(c);
			}
		}
		grew
	}

}

fn unit(v: [f32; 3]) -> [f32; 3] {
	let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
	if l > 0.0 { v.map(|x| x / l) } else { v }
}

fn hidden(class_id: u32) -> Prop {
	Prop { class_id, pos: [0.0; 3], rot: [0.0; 3], mirror: false, order: 0, shown: false, retail_drawn: false, cast: false, anim: rac_formats::anim::PropAnim::new(0), scale: 1.0, tint: None, light: None, index: None, sched: Sched::default(), kind: Kind::Scenery }
}

/// R&C2's `props::placed`: Euler angles of the draw basis (a left-handed basis as `mirror`), the instance factor of the scale.
pub fn placed(m: &MobyRec, c: &MobyClass) -> Prop {
	let (r0, mut r1, r2) = (unit(m.rows[0]), unit(m.rows[1]), unit(m.rows[2]));
	let det = r0[0] * (r1[1] * r2[2] - r1[2] * r2[1]) - r0[1] * (r1[0] * r2[2] - r1[2] * r2[0]) + r0[2] * (r1[0] * r2[1] - r1[1] * r2[0]);
	let mirror = det < -0.5;
	if mirror {
		r1 = r1.map(|x| -x);
	}
	let rot = rac_engine::viewer::euler_from_rows(r0, r1, r2);
	let scale = Prop::placement_scale(m.scale, c);
	let kind = if m.alpha == 0x80 && !m.additive { Kind::Scenery } else { Kind::Retail { alpha: m.alpha, ovr: None, add: m.additive } };
	Prop { class_id: m.class, pos: m.pos, rot, mirror, order: 0, shown: true, retail_drawn: false, cast: false, anim: rac_formats::anim::PropAnim::new(0), scale, tint: None, light: Some(m.light), index: None, sched: Sched::default(), kind }
}

/// The class bounding sphere in the world (1/1024 m), as R&C2's `props::sphere`.
fn sphere(m: &MobyRec, c: &MobyClass, stretch: Option<[f32; 3]>) -> ([f32; 3], Option<f32>) {
	let k = m.scale / c.scale.max(1e-6);
	let rows = if stretch.is_some() { m.rows } else { m.rows.map(unit) };
	let r = rows.map(|v| v.map(|x| x * k));
	let b = c.bsphere;
	let centre = std::array::from_fn(|a| (m.pos[a] + r[0][a] * b[0] + r[1][a] * b[1] + r[2][a] * b[2]) * 1024.0);
	(centre, Some(b[3] * k * 1024.0 * stretch.map_or(1.0, crate::prop_stretch::largest)))
}

#[cfg(test)]
mod tests {
	use super::tint_from;

	#[test]
	fn the_colour_word_tints_the_tail_vertices_only() {
		assert_eq!(tint_from(Some(0x8000_ff40), 90, 100), Some(([0.5, 1.9921875, 0.0], 90)));
		assert_eq!(tint_from(Some(0x8080_8080), 100, 100), None, "a class without tail packets");
		assert_eq!(tint_from(None, 90, 100), None, "flag 0x10 clear");
	}
}

#[test]
fn landing_ownership_follows_packets_without_leaking_into_later_poses() {
	let mut state = crate::native::NativeState::default();
	state.residual.push_back((239, Arc::new(vec![(7, vec![1, 2]), (9, vec![3])])));
	let emitted = |_| Some(Arc::<[u64]>::from([2]));
	assert!(residual_at(&state, 238, emitted).is_none());
	assert_eq!(residual_at(&state, 239, emitted).unwrap(), vec![7]);
	assert!(residual_at(&state, 239, |_| None).is_none());
	assert!(residual_at(&state, 240, emitted).is_none());
	assert!(residual_at(&state, u64::MAX, emitted).is_none());
}
