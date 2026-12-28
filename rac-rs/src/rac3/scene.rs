//! [R3W6] R&C3 mobies on the game thread: every field the moby table (addrs_moby.rs) is walked and each record the game draws
//! becomes a `MobyRec`; every class header a drawn record points at is decoded once per level FROM RAM (`rc2::mobies::moby_class_ram`,
//! R&C2's "RAM class" path), so the hero (its packets live in the run-time block 0x1f28000), class 0x47 and spawned objects take
//! the same path as the level's own classes. No animation yet: a class is drawn in the pose its RAM packets hold (bind pose).
//! The window side (scene_draw.rs) turns the classes into engine prop meshes and the records into props.

use crate::addrs_moby::{self as am, MobyAddrs};
use rac_formats::mobies::MobyClass;
use crate::scene_draw::body64::field_owner::Producer;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// One drawn moby of a field.
#[derive(Clone, Debug, PartialEq)]
pub struct MobyRec {
	/// Record address.
	pub addr: u32,
	/// Retail class number. The renderer keys the same model by its live header address.
	pub retail_id: u16,
	/// The unit this entry draws = the engine class id: the class header address (masked), or a part of it (`moby_parts::key`). A
	/// record that draws the base and parts, or several parts, has one entry per unit.
	pub class: u32,
	/// Class header address (masked).
	pub hdr: u32,
	/// [R3W7] Joint skinning matrices from the record's animation words (`ram_anim::pose_from_ram`), None for a class without joints.
	pub pose: Option<Arc<Vec<[f32; 12]>>>,
	/// [R3W7] Colour override +0x78 while flag +0x34 & 0x10 (R&C2 `Moby::tint`).
	pub tint: Option<u32>,
	pub pos: [f32; 3],
	pub rows: [[f32; 3]; 3],
	pub scale: f32,
	pub alpha: u8,
	pub additive: bool,
	pub light: ([u8; 3], u32),
	/// [b73 H2] The metal pass's own fade: (byte +0x63, alpha +0x23 as read, before `moby_fade::apply`) (`addrs_moby::metal`);
	/// None = the engine's R&C1 rule (a synthetic record).
	pub metal: Option<(u8, u8)>,
}

/// A class decoded from RAM: geometry plus the GS TEX0 word of each AD texture slot (face key `GADGET_TEXTURE_BASE + i`).
pub struct RamClass {
	pub hdr: u32,
	/// [b22 X] Shared: a class whose TEX0 words only moved (`file`) is a new `RamClass` over the same class.
	pub class: Arc<MobyClass>,
	pub tex0: Vec<u64>,
	/// [b22 X, R3-18] A LEVEL class decoded with the level file's textures (file_tex.rs): its faces carry level texture keys
	/// and `tex0` is empty; moved TEX0 words in RAM never rebuild it.
	pub file: bool,
	/// [b22 X] The level's textures, for the keys of `file` classes (window side: scene_draw `build`).
	pub level_tex: Option<Arc<crate::file_tex::LevelTex>>,
	/// [R3W7] Decode generation of this header (a re-decode after the game rewrote its TEX0 words counts up).
	pub rev: u32,
	/// [R3W7] The TEX0 words as the decode saw them (`rc2::mobies::tex0_words`): the game streams moby textures through a VRAM
	/// cache and rewrites these words when a class's texture moves, so a class decoded once points at VRAM that later holds other
	/// texels (the green Veldin robots of run w6a) [C R&C2 rc2::mobies::tex0_words; R&C3 same rule, see our notes section 7].
	pub words: Vec<(u32, u64)>,
	/// [b13 W3] Model generation: counts up only when the CONTENTS under the header changed (another weapon in the held-weapon
	/// buffer), not on a moved TEX0 word. The window reports which model it draws (`scene_draw::built`); until then the class's
	/// packets are left to the overlay (engine gsfull/orphan.rs).
	pub model: u32,
}

/// [b20 P] Fields between two re-checks of the table words (`MobyAddrs::find`: ~20k word tests + the candidates' records).
const REFIND: u64 = 50;

/// Classes decoded per field at most (a class copy + decode is ~0.1..1 ms; the hero's packets lie ~11 MB above its header).
const DECODE_PER_FIELD: usize = 24;

/// The game thread's moby reader. `level` = the generation the window resets its slots on.
#[derive(Default)]
pub struct Reader {
	pub(crate) producer: Producer,
	rigs: crate::ram_anim::Rigs,
	rig_base:u32,
	previous_view: Option<crate::uw_cull::Cull>,
	addrs: Option<MobyAddrs>,
	/// The table address the log named last (a re-find at the same place is not logged again).
	logged: u32,
	key: (u32, u32),
	tried: HashSet<u32>,
	/// Bodies of the level read ahead (`bodies_ahead`): (class header, parts) of the records looked at, and the units.
	ahead: (HashSet<(u32, u16)>, HashSet<u32>),
	pub classes: Vec<Arc<RamClass>>,
	pub level: u64,
	/// The orphan keys of each class seen in a drawn list (`index_keys`; static data of the class, made again on a re-decode).
	idx_keys: HashMap<u32, Vec<u64>>,
	/// [b13 W2] Fields read (the stamp debounce's clock).
	field: u64,
	/// [b13 W2] Per decoded unit: the content stamp at its decode (`weapon_stamp::stamp` of its header) and a different stamp seen
	/// but not yet stable (`weapon_stamp::Seen`).
	stamps: HashMap<u32, crate::weapon_stamp::Seen>,
	/// [b16 W, RV15 B m2] Per unit: the stamp and TEX0 / mip words of a decode that failed; the same pair is not tried again.
	failed: HashMap<u32, (u64, Vec<(u32, u64)>)>,
	/// [b22 X] The level file's textures of this level (file_tex.rs; None until the world is loaded) and the units to decode again
	/// once they arrive (decoded before: with their TEX0 words).
	lt: Option<Arc<crate::file_tex::LevelTex>>,
	redo: HashSet<u32>,
	/// [b36 WX] Per held-weapon unit: the field its current model stopped being drawn natively (`wx_hold`).
	held_wait: HashMap<u32, u64>,
	/// Drawable classes left to the residual packets while their textures load.
	pub residual: Vec<(u32, Vec<u64>)>,
	}

impl Reader {
	pub(crate) fn generation(&self, key: (u32, u32)) -> (u64, bool) {
		let changed = key != self.key;
		(self.level + u64::from(changed), changed)
	}

	pub(crate) fn offers(&mut self, field: u64, list: &[MobyRec]) {
		self.producer.publish(field, &self.classes, list);
	}

	/// This field's drawn mobies (None while the table has no shape, e.g. a level load). `key` = (level, core base): a new key
	/// forgets every class (a new level's headers are other classes at the same addresses).
	pub fn field(&mut self, ram: &[u8], basis: u32, core: u32, key: (u32, u32)) -> Option<Vec<MobyRec>> {
		self.field += 1;
        let prior=std::mem::take(&mut self.rigs);
        let prior=if self.rig_base==core && self.key==key { prior } else { Default::default() };
        self.rig_base=core;
		if key != self.key {
			self.previous_view = None;
			self.key = key;
			self.stamps.clear();
			self.failed.clear();
			self.addrs = None;
			self.tried.clear();
			self.ahead = Default::default();
			rac_engine::viewer::studio::ahead::level();
			self.classes.clear();
			self.idx_keys.clear();
			self.lt = None;
			self.redo.clear();
			self.held_wait.clear();
			self.level += 1;
			// [R3W8] A new level's TEX0 words name other texels (R&C2 scene.rs `Resolver::get`): every held texture, want and mip
			// register set is forgotten before this level's classes register theirs.
			rac_engine::gsfull::texreq::set_in_use(std::iter::empty());
			rac_engine::gsfull::texreq::level_reset();
			// R&C3's moby textures are 8H texels in the frame buffer's top byte that change every few fields without a counted upload
			// [C: run tl1]: the engine's alpha-plane guard (made for R&C2's chrome map) would refuse every such read.
			rac_engine::gsfull::texreq::set_alpha_guard(false);
			// [b18 FUR] A full-GS run (compare picture, F1) draws the robots' mip-only words as they are: their resident names (decode_tex)
			// are read at those draws too, not after the field from a VRAM ring slot that another class reuses.
			rac_engine::gsfull::texreq_resident::set_at_gs(true);
			rac_engine::gsfull::texreq_mips::clear();
			rac_engine::gsfull::orphan::clear();
			crate::metal::level_reset();
		}
		// [b20 P, R3-11] A table found once is checked again now and then: a pick made while the level was still coming in (LOAD GAME:
		// a pointer list at basis + 0xd94 won at field 1426 and was kept for the whole session) gives way to the real table.
		if self.field % REFIND == 0 && !am::old_rule() {
			if let (Some(old), Some(now)) = (self.addrs, MobyAddrs::find(ram, basis, core)) {
				if now != old {
					eprintln!("rac3: native: moby table words at {:#x} (re-check; were {:#x})", now.table, old.table);
					self.logged = now.table;
					self.addrs = Some(now);
				}
			}
		}
		let t = match self.addrs.as_ref().and_then(|a| a.read(ram, core)) {
			Some(t) => t,
			None => {
				self.addrs = MobyAddrs::find(ram, basis, core);
				let a = self.addrs.as_ref()?;
				if a.table != self.logged {
					self.logged = a.table;
					eprintln!("rac3: native: moby table words at {:#x}", a.table);
				}
				a.read(ram, core)?
			}
		};
		crate::cam_mobys::table(self.addrs.as_ref().map(|a| a.table));
		// [b22 X] The level file's textures, once the world has loaded them: the level classes decoded before are decoded again.
		if self.lt.is_none() {
			if let Some(l) = crate::file_tex::level(key.0 as u64) {
				let is_level = |c: &Arc<RamClass>| unit_key(c.hdr, core).is_some_and(|k| l.remap.contains_key(&k));
				let n = self.classes.iter().filter(|c| is_level(c)).count();
				eprintln!("rac3: level {}: {} level classes draw with their level-file textures when read from RAM ({n} decoded before)", key.0, l.remap.len());
				self.redo.extend(self.classes.iter().filter(|c| is_level(c)).map(|c| c.hdr));
				self.lt = Some(l);
			}
		}
		crate::lake::observe(key.0, ram, t, basis);
		crate::barriers::observe(key.0, ram, t);
		let extra = crate::uw_cull::extra(ram, basis, t.records(), core, &mut self.previous_view);
		let mut cache=crate::ram_anim::Decode::new(ram,prior);
        let mut list = read_cached(ram,t.records(),core,&extra,&mut cache);
        self.rigs=cache.finish();
		crate::ship_monitor::hand_over(ram, &mut list); // [b74 BW] a cockpit call's cockpit + speaker go to the GS overlay (orphan runs)
		// Records with a class word that cannot be a class header (run sk3_02, Florana, fields 3250..3500: 48 such classes in a
		// burst, e.g. 0x12716e2 -> "class pointer 0x525252 below the header") [C the log lines; C runs sk3_02 / ck2_02: the level
		// reloads after a death, the table words lost their shape and the finder took three other words at 0x1e56d4 for them]:
		// a list that is mostly such records is no moby table, so the words are looked for again next field; single ones are left out.
		let bad = list.iter().filter(|m| !class_shape(ram, m.hdr)).count();
		if bad > 0 {
			if bad * 4 > list.len() {
				self.addrs = None;
				return None;
			}
			list.retain(|m| class_shape(ram, m.hdr));
		}
		// [b20 P, review 19 B n8] After the class-shape filter: the blast domes (`fx_lights::note_domes`, called from here) never take
		// the garbage headers of a broken table during a death reload.
		if key.0 == 19 && rac_engine::gfx::graphics().enhanced() {
			crate::detached_light::inherit(ram, &mut list);
		}
		let left_out = crate::moby_dbg::apply(ram, &mut list);
		crate::ground::table(t.start);
		let hidden = crate::water_fx::splashes(ram, &mut list); // [PC] the game's splash gives way to the engine's thrown water
		let held_back = crate::weapon_shape::hold(ram, &mut list); // [PC] the weapon's first shape until its big transformation
        rac_engine::viewer::gpu::glass::classes(list.iter().filter(|m| m.class == m.hdr)
            .filter_map(|m| Some((m.class, crate::addrs_moby::class_id(ram, m.addr)?))));
		rac_engine::viewer::gpu::soft_sheet::classes(list.iter().map(|m| (m.class, m.retail_id)), &[0x1ae5]); // map 11: domed cloud sheets
		crate::glow::treasures(list.iter().map(|m| (m.class, m.retail_id)));
		crate::wx2_menu::add(ram, &mut list); // [b37 WX2] the menu model's class (drawn over the menu, never in the world)
		let loading = self.tried.is_empty() && self.producer.started();
		let mut budget = DECODE_PER_FIELD;
		// In a terminal or a cinematic the player's resident class can exist
		// long before the first visible packet. Prepare its local appearance
		// with the other scene models. Never add a hidden record to the draw.
		if self.tried.is_empty() && am::drawn(ram, t.start)==Some(false)
			&& self.prime_body(ram, core, t.start, key.0) {
			budget -= 1;
		}
		self.decode_visible(ram, core, &list, &mut budget);
		let mut native = self.recheck_textures(ram, core, &list, &mut budget);
		if budget == DECODE_PER_FIELD {
			self.bodies_ahead(ram, core, t.records());
		} else if loading {
			self.producer.scout(ram, key, t.records(), &self.tried, self.lt.as_ref());
		}
		for c in hidden.into_iter().chain(left_out) {
			native.extend(self.idx_keys.entry(c).or_insert_with(|| index_keys(ram, c)).iter());
		}
		// The held weapon reuses one buffer.
		native.extend(held_back.into_iter().flat_map(|u| index_keys(ram, u)));
		crate::ship_monitor::check(ram, self.field, &list, &native);
		rac_engine::gsfull::orphan::set_native(native.into_iter());
		if crate::moby_census::every() > 0 {
			let (bl, built) = crate::scene_draw::built();
			let built = if bl == self.level { built } else { HashMap::new() };
			let failed = |u: u32| self.failed.contains_key(&u) || self.tried.contains(&u) && !self.classes.iter().any(|c| c.hdr == u);
			crate::moby_census::field(ram, self.level, self.field, &list, &self.classes, &self.idx_keys, &failed, &built);
		}
		Some(list)
	}

	fn decode_visible(&mut self, ram: &[u8], core: u32, list: &[MobyRec], budget: &mut usize) {
		for m in list {
			if *budget == 0 {
				break;
			}
			if self.tried.insert(m.class) {
				*budget -= 1;
				match decode_tex(ram, m.class, core, self.lt.as_deref()) {
					Ok((mut class, tex0, words, file)) => {
						crate::ice_floor::shell(self.key.0, am::class_id(ram, m.addr), &mut class.mesh);
						crate::studio::mark(self.key.0, am::class_id(ram,m.addr), &mut class);
						self.stamps.insert(m.class, seen_unit(ram, crate::moby_parts::split(m.class).0));
						let level_tex = self.lt.clone().filter(|_| file);
						let live = RamClass { hdr: m.class, class: Arc::new(class), tex0, file, level_tex, rev: 0, words, model: 0 };
						self.classes.push(self.producer.promote(ram, m, live));
					}
					Err(e) => {
						self.producer.invalidate();
						eprintln!("rac3: native: moby class {:#x}: {e}", m.class);
					}
				}
			}
		}
	}
}

impl Reader {
	/// In a field without another decode: up to two bodies of the level that were not in view yet go to the engine, which reads their detailed
	/// forms on a thread of its own. Only for that: they become classes of the picture when they are drawn, as before.
	fn bodies_ahead(&mut self, ram: &[u8], core: u32, records: impl Iterator<Item = u32>) {
		if !rac_engine::viewer::studio::ahead::on() {
			self.producer.scout(ram, self.key, records, &self.tried, self.lt.as_ref());
			return;
		}
		let mut left = 2;
		for r in records {
			let (Some(hdr), Some(raw)) = (am::class_header(ram, r), am::part_mask(ram, r)) else { continue };
			// The weapon in the hand: one buffer for all of them.
			if hdr == 0x19_1ed0 || self.ahead.0.contains(&(hdr, raw)) || !class_shape(ram, hdr) {
				continue;
			}
			let mut rest = false;
			for unit in crate::moby_parts::units(ram, hdr, raw) {
				if self.tried.contains(&unit) || self.ahead.1.contains(&unit) {
					continue;
				}
				if left == 0 {
					rest = true;
					break;
				}
				left -= 1;
				self.ahead.1.insert(unit);
				if let Ok((mut class, words, watched, file)) = decode_tex(ram, unit, core, self.lt.as_deref()) {
					crate::ice_floor::shell(self.key.0, am::class_id(ram, r), &mut class.mesh);
					crate::studio::mark(self.key.0, am::class_id(ram, r), &mut class);
					let level = self.lt.as_ref().filter(|_| file).map(Arc::downgrade);
					self.producer.remember(ram, r, unit, &class, &words, &watched, self.lt.as_ref().filter(|_| file));
                    rac_engine::viewer::studio::ahead::want(class, Box::new(crate::native::images::Early { level, words }));
				}
			}
			if rest {
				return;
			}
			self.ahead.0.insert((hdr, raw));
		}
	}

	fn prime_body(&mut self, ram: &[u8], core: u32, actor: u32, level: u32) -> bool {
		if !rac_engine::viewer::studio::active(level as usize) || am::class_id(ram, actor) != Some(0)
			|| am::part_mask(ram, actor) != Some(0) { return false; }
		let Some(hdr) = am::class_header(ram, actor).filter(|&p| class_shape(ram, p)) else { return false; };
		let Ok((mut class, tex0, words, file)) = decode_tex(ram, hdr, core, self.lt.as_deref()) else { return false; };
		crate::studio::mark(level, Some(0), &mut class);
		if !class.mesh.name.starts_with("costume/") || class.mesh.faces.is_empty() { return false; }
		self.tried.insert(hdr);
		self.stamps.insert(hdr, seen_unit(ram, hdr));
		let level_tex = self.lt.clone().filter(|_| file);
		self.classes.push(Arc::new(RamClass { hdr, class: Arc::new(class), tex0, file, level_tex, rev: 0, words, model: 0 }));
		true
	}

	/// [R3W7] Each drawn class whose TEX0 words the game rewrote since its decode is decoded again (within the field's budget).
	/// [b13 W2] So is one whose CONTENTS changed under the same header (`weapon_stamp`): the held weapon is one buffer for every
	/// weapon (0x191ed0), and two weapons can share the TEX0 / mip words; the new stamp must be seen in two fields (a copy in
	/// progress never decodes). A re-decode also makes the class's orphan keys again (another weapon = other index lists).
	/// Returns the index-list keys of the decoded classes of `list` (the packets of the native mobies, engine gsfull/orphan.rs).
	fn recheck_textures(&mut self, ram: &[u8], core: u32, list: &[MobyRec], budget: &mut usize) -> Vec<u64> {
		let mut seen = HashSet::new();
		let mut native = Vec::new();
		self.residual.clear();
		let mut stamps: HashMap<u32, u64> = HashMap::new();
		let (built_level, built) = crate::scene_draw::built();
		// [b14 R m1] A BUILT set of another level generation counts for nothing (the window has not built this level's units yet).
		let built = if built_level == self.level { built } else { HashMap::new() };
		for m in list {
			if !seen.insert(m.class) {
				continue;
			}
			let Some(i) = self.classes.iter().position(|c| c.hdr == m.class) else { continue };
			let hdr = crate::moby_parts::split(m.class).0;
			let stamp = *stamps.entry(hdr).or_insert_with(|| content_stamp(ram, hdr));
			let e = self.stamps.entry(m.class).or_insert_with(|| seen_unit(ram, hdr));
			// [RV13 M1] The model follows the stored stamp, not the debounce: a switch that also moves the TEX0 words decodes at
			// once (first sighting, debounce still `same`) and must still count as a new model.
			let changed = stamp != e.stamp;
			let same = e.same(stamp, self.field, || crate::weapon_stamp::shape(ram, hdr)); // [P89 SWITCH]
			if changed && (same || *budget == 0) { self.producer.invalidate(); }
			let px_st = *e;
			let words = watched(ram, m.class);
			let mut moved = words.as_ref().is_some_and(|w| *w != self.classes[i].words);
			// [b22 X, R3-18] A class drawn with the level file's textures never rebuilds for moved words (the ring moving a texture
			// changes nothing it draws): only the words it remembers follow them.
			if moved && !changed && self.classes[i].file {
				if let Some(w) = words.clone() {
					let c = &self.classes[i];
					self.classes[i] = Arc::new(RamClass { words: w, hdr: c.hdr, class: c.class.clone(), tex0: Vec::new(), file: true, level_tex: c.level_tex.clone(), rev: c.rev, model: c.model });
				}
				moved = false;
			}
			// [b26 R] The flag is taken only when the decode runs: a class over this field's budget keeps it for the next field.
			let redo = self.redo.contains(&m.class);
			// [b16 W, RV15 B m2] A failed decode keeps the old words in `classes`, so `moved` stays true: without this the same
			// failed decode ran every field. It is tried again once the stamp or the words differ from the failed try's.
			let now_words = words.as_deref().unwrap_or(&[]);
			let tried = self.failed.get(&m.class).is_some_and(|f| f.0 == stamp && f.1 == now_words);
			if *budget > 0 && !tried && (decode_now(changed, same, moved) || redo) {
				*budget -= 1;
				self.redo.remove(&m.class);
				if let Ok((mut class, tex0, now, file)) = decode_tex(ram, m.class, core, self.lt.as_deref()) {
					crate::ice_floor::shell(self.key.0, am::class_id(ram, m.addr), &mut class.mesh);
					crate::studio::mark(self.key.0, am::class_id(ram,m.addr), &mut class);
					let rev = self.classes[i].rev.wrapping_add(1);
					let model = self.classes[i].model.wrapping_add(u32::from(changed));
					if log_on() && (rev <= 3 || changed) {
						let why = if !changed { "TEX0 words moved" } else { "contents changed" };
						eprintln!("rac3: native: moby class {:#x} {why} (rev {rev}): {:x?}", m.class, tex0);
					}
					let level_tex = self.lt.clone().filter(|_| file);
					self.classes[i] = Arc::new(RamClass { hdr: m.class, class: Arc::new(class), tex0, file, level_tex, rev, words: now, model });
					self.idx_keys.insert(m.class, index_keys(ram, m.class));
					self.failed.remove(&m.class);
				} else {
					self.producer.invalidate();
					self.failed.insert(m.class, (stamp, now_words.to_vec()));
					if log_on() {
						// [b14 R n1] The old model stays (no retry per field): a stale gun is traceable in the log.
						eprintln!("rac3: native: moby class {:#x}: decode after a change failed (stamp {stamp:#x}, words moved {moved})", m.class);
					}
				}
				// A failed decode is not tried again for the same contents (the next change of stamp or words tries).
				self.stamps.insert(m.class, seen_unit(ram, hdr));
			}
			if self.producer.started() && (self.failed.contains_key(&m.class) || self.redo.contains(&m.class)
				|| words.as_ref() != Some(&self.classes[i].words)) {
				self.producer.invalidate();
			}
			let keys = self.idx_keys.entry(m.class).or_insert_with(|| index_keys(ram, m.class));
			// [b13 W3] Only a class whose current model the window draws is native: a class waiting for its textures (scene_draw
			// TEX_WAIT, up to 2 s), one whose mesh has no faces, or a new weapon not built yet is drawn by the overlay meanwhile
			// (before, such a class was drawn by nobody: R3-8).
			let nd = native_drawn(&built, m.class, self.classes[i].model);
			if crate::addrs_moby::BOOT_DATA.contains(&hdr) && std::env::var_os("RAC3_PXLOG").is_some() {
				static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
				let v = u64::from(nd) | u64::from(self.classes[i].model) << 1 | (stamp & 0xffff_ffff) << 32;
				if LAST.swap(v, std::sync::atomic::Ordering::Relaxed) != v {
					eprintln!("px: weapon field {} native {nd} model {} stamp {stamp:#x} stored {:#x} {px_st:x?} keys {}", self.field, self.classes[i].model, px_st.stamp, keys.len());
				}
			}
			if crate::wx2_menu::is_menu(m) {
				crate::wx2_menu::set_ready(nd); // [b37 WX2] its runs are the engine's menu runs, never the orphan set's
			} else if nd || (built_level == self.level && !self.classes[i].class.mesh.faces.is_empty()
				&& crate::scene_draw::textures_ready(&self.classes[i])) {
				// The window takes ready meshes before drawing this snapshot, even
				// if it has not yet published them in BUILT.
				native.extend(keys.iter());
			} else if crate::addrs_moby::BOOT_DATA.contains(&hdr) {
				// [b36 WX, standing rule] The held weapon between a switch and its native build (1..2 fields; ~10 after a load) is
				// left out of the picture instead of being drawn by the GS overlay at PS2 resolution.
				let since = *self.held_wait.entry(m.class).or_insert(self.field);
				if crate::wx_hold::hide(self.field - since, self.failed.contains_key(&m.class)) {
					native.extend(index_keys(ram, m.class));
				}
			} else if !keys.is_empty() && !self.classes[i].class.mesh.faces.is_empty() {
				self.residual.push((m.class, keys.clone()));
			}
			if nd {
				self.held_wait.remove(&m.class);
			}
		}
		native
	}
}

pub(crate) use am::class_shape;

/// [b14 R m2] The content stamp of the class at `hdr`: only the boot program's data holds a buffer whose contents change under one header
/// (the held weapon, 0x191ed0); a level class never changes under its header and the run-time hero block is rewritten by the game
/// without a model change, so every other class has the constant stamp 0 (no hashing per field, no false model bump).
fn content_stamp(ram: &[u8], hdr: u32) -> u64 {
	// [b37 WX2] The menu model's buffer is the other one (wx2_menu.rs).
	if am::BOOT_DATA.contains(&hdr) || hdr == crate::wx2_menu::MENU_CLASS { crate::weapon_stamp::stamp(ram, hdr) } else { 0 }
}

/// [P89 SWITCH] The class at `hdr` as it is decoded now (a class without a content stamp has the constant shape 0 too).
fn seen_unit(ram: &[u8], hdr: u32) -> crate::weapon_stamp::Seen {
	let stamp = content_stamp(ram, hdr);
	crate::weapon_stamp::Seen::new(stamp, if stamp == 0 { 0 } else { crate::weapon_stamp::shape(ram, hdr) })
}

/// [b15 P, review m7] Does `recheck_textures` decode this field? `changed`: the contents stamp differs from the one stored; `same`: the
/// debounce still treats it as unchanged (a new stamp seen for the first time, or a stable one); `moved`: the TEX0 / mip words moved.
/// A stamp seen once is a copy in progress: its first sighting decodes nothing, not even for moved words (half-copied packets, then a
/// second decode and model bump when the copy ends); the debounce decodes it the next field it stands. Moved words with an unchanged
/// stamp decode at once (the texture swap of a class whose contents do not change).
fn decode_now(changed: bool, same: bool, moved: bool) -> bool {
	!same || (moved && !changed)
}

/// [b13 W3] Does the window draw model `model` of class unit `unit` (`built` = `scene_draw::built`)?
fn native_drawn(built: &HashMap<u32, u32>, unit: u32, model: u32) -> bool {
	built.get(&unit) == Some(&model)
}

fn log_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var_os("RAC3_LOG").is_some())
}

/// The drawn records of `records`: live (slot < 0xfd, class loaded), drawn by the game this field (+0x31), alpha >= 8 (retail skips
/// fainter ones); one entry per unit the record draws (`moby_parts::units`: the base class and / or parts of it).
pub fn read_list(ram: &[u8], records: impl Iterator<Item = u32>, core: u32) -> Vec<MobyRec> {
	read_list_wide(ram, records, core, &[])
}

/// `read_list` plus the records `extra` (uw_cull.rs: left out by the game only at its 16:9 side planes, inside the wide window).
pub fn read_list_wide(ram: &[u8], records: impl Iterator<Item = u32>, core: u32, extra: &[u32]) -> Vec<MobyRec> {
    read_cached(ram,records,core,extra,&mut crate::ram_anim::Decode::new(ram,Default::default()))
}
fn read_cached(ram:&[u8],records:impl Iterator<Item=u32>,core:u32,extra:&[u32],cache:&mut crate::ram_anim::Decode<'_>) -> Vec<MobyRec> {
	let mut out = Vec::new();
	for r in records {
		if !am::live_record(ram, r, core) || (am::drawn(ram, r) != Some(true) && !extra.contains(&r) && !rac_engine::texcensus::on()) {
			continue;
		}
		let (Some(class), Some(pos), Some(rows), Some(scale), Some(alpha), Some(light)) =
			(am::class_header(ram, r), am::position(ram, r), am::rows(ram, r), am::scale(ram, r), am::alpha(ram, r), am::light(ram, r))
		else {
			continue;
		};
		// Quick 69, V5 Hurricane. The GS draws a luminous streak for 1881.
		// Its opaque tracking mesh duplicates the captured effect in native.
		let retail_id = am::class_id(ram, r).unwrap_or(u16::MAX);
		if retail_id == 0x1881 && am::flags(ram,r) == Some(0x100) {
			continue;
		}
		if alpha < 8 || !scale.is_finite() || pos.iter().any(|x| !x.is_finite()) {
			continue;
		}
		let pose = crate::ram_anim::cached_pose(cache, r).ok().filter(|p| !p.is_empty() && p.iter().flatten().all(|x| x.is_finite())).map(Arc::new);
		let raw = am::part_mask(ram, r).unwrap_or(0);
		let raw = crate::upgrade::attachments::held_mask(ram, class, retail_id, raw);
		let rec = MobyRec { addr: r, retail_id, class, hdr: class, pose, tint: am::tint(ram, r), pos, rows, scale, alpha, additive: am::additive(ram, r).unwrap_or(false), light, metal: am::metal(ram, r) };
		if raw == 0 || !class_shape(ram, class) {
			out.push(rec);
			continue;
		}
		out.extend(crate::moby_parts::units(ram, class, raw).into_iter().map(|u| MobyRec { class: u, ..rec.clone() }));
	}
	out
}

/// A class from RAM: a copy from the header on, growing until the decode finds every packet (pointers are absolute RAM addresses).
pub fn decode(ram: &[u8], unit: u32) -> Result<(MobyClass, Vec<u64>), String> {
	let (hdr, bit) = crate::moby_parts::split(unit);
	if bit.is_some() {
		let (first, count) = crate::moby_parts::range(ram, unit).ok_or("part without packets")?;
		return rac_formats::rc2::mobies::moby_class_ram_part(ram, hdr as usize, hdr, first, count).map_err(|e| e.to_string());
	}
	crate::metal::scan(ram, hdr);
	let mut last = Err("empty".to_string());
	for win in [1usize << 18, 1 << 20, 1 << 22, 1 << 24, usize::MAX] {
		let end = (hdr as usize).saturating_add(win).min(ram.len());
		last = rac_formats::rc2::mobies::moby_class_ram(&ram[..end], hdr as usize, hdr).map_err(|e| e.to_string());
		if last.is_ok() || end == ram.len() {
			break;
		}
	}
	last
}

/// [R3W8] `decode` with the texture words the window draws: each slot's mip registers go to `texreq_mips` (the GS level choice and
/// the mip chain the engine samples), and a mip-only word (TBP0 0: level 0 not in VRAM, ONE word shared by every class the VRAM ring
/// parks in that slot, its "level 0" = the frame buffer at block 0) becomes its first resident level's own word (`texreq_resident`,
/// R&C2 b46 U5) [C Veldin dump f19: 11 of 19 drawn classes have TBP0-0 words, e.g. the robots 0x1556880 8005d9c5dd308000, 0x14f4e40
/// 8005c905dd308000; I: as decoded they drew block-0 / foreign texels = the green / rust robots of run w7a]. Third: the watched words
/// (`watched`).
pub fn decode_tex(ram: &[u8], unit: u32, core: u32, lt: Option<&crate::file_tex::LevelTex>) -> Result<(MobyClass, Vec<u64>, Vec<(u32, u64)>, bool), String> {
	read_textures(ram, unit, core, lt, true)
}

pub(crate) fn read_textures(ram: &[u8], unit: u32, core: u32, lt: Option<&crate::file_tex::LevelTex>, register: bool)
	-> Result<(MobyClass, Vec<u64>, Vec<(u32, u64)>, bool), String> {
	// [b22 X, R3-18] A level class takes the level file's textures: no TEX0 word of it is read from GS memory for its faces.
	if let Some(lt) = lt {
		match crate::file_tex::decode(ram, unit, core, lt) {
			Ok(class) => return Ok((class, Vec::new(), watched(ram, unit).unwrap_or_default(), true)),
			Err(crate::file_tex::No::NotLevel) => {}
			Err(e) => {
				if log_on() {
					eprintln!("rac3: native: unit {unit:#x}: not drawn from the level file ({e:?}); its TEX0 words are read");
				}
			}
		}
	}
	let (class, mut tex0) = decode(ram, unit)?;
	let hdr = crate::moby_parts::split(unit).0;
	for (t, mm) in rac_formats::rc2::mobies::slot_mips(ram, hdr as usize, crate::moby_parts::range(ram, unit)).unwrap_or_default() {
		let regs = [mm.tex1, mm.mip1, mm.mip2];
		if register { rac_engine::gsfull::texreq_mips::set(t, regs); }
		if let Some((w, r)) = rac_engine::gsfull::texreq_resident::resident(t, &regs) {
			if register { rac_engine::gsfull::texreq_mips::set(w, r); }
			tex0.iter_mut().filter(|x| **x == t).for_each(|x| *x = w);
		}
	}
	// Ask before the first matching draw, while the level is still loading.
	// Waiting for the window to take this class misses its first upload.
	if register && !class.mesh.faces.is_empty() {
		for &t in &tex0 {
			rac_engine::gsfull::texreq::want_prog(t, crate::scene_draw::MOBY_PROG);
		}
	}
	Ok((class, tex0, watched(ram, unit).unwrap_or_default(), false))
}

/// [b22 X] The level-table key of class header `hdr` (its offset in the core), None below the core.
fn unit_key(hdr: u32, core: u32) -> Option<u32> {
	crate::moby_parts::split(hdr).0.checked_sub(core)
}

/// [b20 P] `index_keys` for the census (moby_census.rs).
pub(crate) fn index_keys_of(ram: &[u8], unit: u32) -> Vec<u64> {
	index_keys(ram, unit)
}

/// The orphan keys of a class's index lists (engine gsfull/orphan.rs `key`).
fn index_keys(ram: &[u8], unit: u32) -> Vec<u64> {
	use rac_engine::gsfull::orphan::model_keys;
	use rac_formats::rc2::mobies;
	let (hdr, bit) = crate::moby_parts::split(unit);
	let hdr = hdr as usize;
	let Some(bit) = bit else {
		return model_keys(hdr, [], |h, head| mobies::index_lists(ram, h, head).unwrap_or_default());
	};
	let Some(part) = mobies::PartTable::read(ram, hdr).and_then(|table| table.get(bit)) else { return Vec::new() };
	model_keys((part.near.first, part.near.count), part.far, |(first, count), head| {
		mobies::index_lists_part(ram, hdr, head, first, count).unwrap_or_default()
	})
}

/// The RAM words whose change makes a class decode again: its TEX0 words and its slots' mip registers (the game can move a class's
/// levels without rewriting its TEX0; R&C2 scene.rs `ram_unit`).
pub fn watched(ram: &[u8], unit: u32) -> Option<Vec<(u32, u64)>> {
	let (hdr, part) = (crate::moby_parts::split(unit).0 as usize, crate::moby_parts::range(ram, unit));
	let mut w = rac_formats::rc2::mobies::tex0_words(ram, hdr, part).ok()?;
	w.extend(rac_formats::rc2::mobies::mip_words(ram, hdr, part).unwrap_or_default());
	Some(w)
}

/// Mobies of one field by class (tests and logs).
pub fn by_class(list: &[MobyRec]) -> HashMap<u32, usize> {
	let mut m = HashMap::new();
	for r in list {
		*m.entry(r.class).or_default() += 1;
	}
	m
}

#[cfg(test)]
mod tests {
	use super::*;

	/// [b14 R m2] Only a boot-data class gets a content stamp; every other class is the constant 0.
	#[test]
	fn only_the_boot_data_buffer_is_stamped() {
		let mut ram = vec![0u8; 0x20_0000];
		let put = |ram: &mut Vec<u8>, h: usize| {
			ram[h..h + 4].copy_from_slice(&((h + 0x100) as u32).to_le_bytes());
			ram[h + 4] = 1;
		};
		put(&mut ram, 0x191ed0);
		let a = content_stamp(&ram, 0x191ed0);
		ram[0x191ed0 + 0x100 + 4] = 9;
		assert_ne!(content_stamp(&ram, 0x191ed0), a, "a row change moves the boot-data stamp");
		assert_eq!(content_stamp(&ram, 0x120000), 0, "a class outside the boot data");
		assert_eq!(content_stamp(&ram, 0x1f_0000), 0, "a heap class");
	}

	#[test]
	fn only_the_drawn_model_is_native() {
		let mut built = HashMap::new();
		assert!(!native_drawn(&built, 0x191ed0, 0), "not built yet: the overlay draws it");
		built.insert(0x191ed0, 0);
		assert!(native_drawn(&built, 0x191ed0, 0));
		assert!(!native_drawn(&built, 0x191ed0, 1), "a new weapon in the same buffer, its mesh not built");
		assert!(!native_drawn(&built, 0x8019_1ed0, 0), "a part unit is its own entry");
	}

	#[test]
	fn class_shape_refuses_what_is_no_header() {
		let mut ram = vec![0u8; 0x1000];
		let mut put = |v: u32| ram[0x100..0x104].copy_from_slice(&v.to_le_bytes());
		put(0x200);
		assert!(class_shape(&ram, 0x100));
		assert!(!class_shape(&ram, 0x102), "not word-aligned");
		assert!(!class_shape(&ram, 0x2000), "outside RAM");
		let mut ram = vec![0u8; 0x1000];
		ram[0x100..0x104].copy_from_slice(&0x80u32.to_le_bytes());
		assert!(!class_shape(&ram, 0x100), "table below the header");
		ram[0x100..0x104].copy_from_slice(&0x0100_0000u32.to_le_bytes());
		assert!(!class_shape(&ram, 0x100), "table outside RAM");
	}

	#[test]
	#[ignore]
	fn veldin_dump_mobies_and_classes_decode() {
		let Ok(p) = std::env::var("RC3_RAM") else { return };
		let ram = std::fs::read(p).unwrap();
		let a = crate::addrs::Addrs::find(&ram).expect("camera block");
		let core = a.core_base(&ram).unwrap();
		let mut rd = Reader::default();
		let list = rd.field(&ram, a.basis, core, (1, core)).expect("moby table");
		let hero = list.iter().find(|m| m.class == 0x140f6c0);
		eprintln!("{} drawn records, {} classes", list.len(), by_class(&list).len());
		// [C Veldin dump] 324+ live records, of which the game drew 41 this field (+0x31 = in view).
		let t = MobyAddrs::find(&ram, a.basis, core).unwrap().read(&ram, core).unwrap();
		let live = t.records().filter(|&r| am::live_record(&ram, r, core)).count();
		eprintln!("{live} live records");
		assert!(live > 100 && list.len() >= 20, "live {live}, drawn {}", list.len());
		// Every class decodes within a few fields.
		for _ in 0..40 {
			rd.field(&ram, a.basis, core, (1, core));
		}
		let n = by_class(&list).len();
		eprintln!("decoded {} of {} classes", rd.classes.len(), n);
		assert!(rd.classes.len() * 10 >= n * 8, "decoded {} of {n}", rd.classes.len());
		assert!(hero.is_some(), "hero record drawn");
		let h = rd.classes.iter().find(|c| c.hdr == 0x140f6c0).expect("hero class decoded from RAM");
		eprintln!("hero: {} faces, {} vertices, {} TEX0", h.class.mesh.faces.len(), h.class.mesh.positions.len(), h.tex0.len());
		assert!(h.class.mesh.faces.len() > 100);
		// [R3W7] The hero's pose from its record: finite joint matrices that are not all the bind pose (World * InvBind = identity).
		let hr = hero.unwrap();
		let anim = am::anim(&ram, hr.addr).unwrap();
		eprintln!("hero record {:#x} anim {anim:x?} skin {} metal {}", hr.addr, h.class.skin.len(), h.class.metal.len());
		let pose = crate::ram_anim::pose_from_ram(&ram, hr.addr).expect("hero pose from RAM");
		eprintln!("hero pose: {} joints, fx records {}", pose.len(), crate::ram_anim::joint_records(&ram, hr.addr).len());
		assert!(pose.len() > 10 && pose.iter().flatten().all(|x| x.is_finite()));
		let id = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
		let moved = pose.iter().filter(|m| m.iter().zip(&id).any(|(a, b)| (a - b).abs() > 1e-3)).count();
		eprintln!("hero pose: {moved} of {} joints off the bind pose", pose.len());
		assert!(moved * 2 > pose.len(), "animated pose differs from the bind pose");
		assert!(hr.pose.is_some(), "read_list carries the pose");
		let posed = list.iter().filter(|m| m.pose.is_some()).count();
		eprintln!("{posed} of {} drawn records posed", list.len());
		// [R3W7] Texture words per class (task: green robots).
		for c in &rd.classes {
			let n = list.iter().filter(|m| m.class == c.hdr).count();
			let cid = list.iter().find(|m| m.class == c.hdr).and_then(|m| am::class_id(&ram, m.addr));
			eprintln!("class {:#x} id {cid:x?} x{n}: {} faces, joints {}, tex0 {:x?}", c.hdr, c.class.mesh.faces.len(), c.class.joints, c.tex0);
		}
		// [R3W8] Mip-only words (TBP0 0) are renamed to their first resident level where the slot names one.
		let raw: usize = rd.classes.iter().map(|c| decode(&ram, c.hdr).unwrap().1.iter().filter(|&&t| t & 0x3fff == 0).count()).sum();
		let left: usize = rd.classes.iter().map(|c| c.tex0.iter().filter(|&&t| t & 0x3fff == 0).count()).sum();
		eprintln!("TBP0-0 slot words: {raw} as decoded, {left} after texreq_resident");
		assert!(left < raw, "no mip-only word renamed");
	}

	/// Find-out tool: every live record of a RAM dump (RC3_RAM) with the reason it is drawn or left out, and each class's decode.
	#[test]
	#[ignore]
	fn dump_census() {
		let Ok(p) = std::env::var("RC3_RAM") else { return };
		let ram = std::fs::read(p).unwrap();
		let a = crate::addrs::Addrs::find(&ram).expect("camera block");
		let core = a.core_base(&ram).unwrap();
		let t = MobyAddrs::find(&ram, a.basis, core).unwrap().read(&ram, core).unwrap();
		let eye = crate::addrs::View::read(&ram, &a).map(|v| v.eye).unwrap_or_default();
		eprintln!("eye {eye:?} core {core:#x} records {}", t.records().count());
		let max: f32 = std::env::var("RC3_DIST").ok().and_then(|v| v.parse().ok()).unwrap_or(40.0);
		let mut classes: HashMap<u32, String> = HashMap::new();
		for r in t.records() {
			let (cl, pos) = (am::class_header(&ram, r).unwrap_or(0), am::position(&ram, r).unwrap_or_default());
			let d = ((pos[0] - eye[0]).powi(2) + (pos[1] - eye[1]).powi(2) + (pos[2] - eye[2]).powi(2)).sqrt();
			if !(d <= max) {
				continue;
			}
			if !am::live_record(&ram, r, core) {
				eprintln!("NOT LIVE rec {r:#x} class {cl:#x} slot {:x?} id {:x?} dist {d:.1} pos {pos:?}", ram.get((r + am::SLOT) as usize), am::class_id(&ram, r));
				continue;
			}
			let pose = crate::ram_anim::pose_from_ram(&ram, r).map(|p| p.len());
			eprintln!("pos {pos:?} rows {:?} pose {pose:?}", am::rows(&ram, r).map(|m| m[0]));
			let info = classes.entry(cl).or_insert_with(|| match decode(&ram, cl) {
				Ok((c, t)) => format!("{} faces, {} metal, {} skin, joints {}, tex0 {t:x?}", c.mesh.faces.len(), c.metal.len(), c.skin.len(), c.joints),
				Err(e) => format!("DECODE FAILS: {e}"),
			});
			eprintln!(
				"rec {r:#x} class {cl:#x} id {:x?} dist {d:.1} drawn {:?} alpha {:?} flags {:x?} parts {:x?} scale {:?} | {info}",
				am::class_id(&ram, r), am::drawn(&ram, r), am::alpha(&ram, r), am::flags(&ram, r), am::part_mask(&ram, r), am::scale(&ram, r)
			);
		}
	}

	/// [W4] Find-out tool (R3-3): one class (RC3_CLASS, default the Veldin robot 0x1556880) of a RAM dump (RC3_RAM): its packets,
	/// skin joints, texture words and, per drawn record, the posed mesh's longest edges against the bind mesh.
	#[test]
	#[ignore]
	fn class_geometry() {
		let Ok(p) = std::env::var("RC3_RAM") else { return };
		let ram = std::fs::read(p).unwrap();
		let hdr = std::env::var("RC3_CLASS").ok().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0x1556880);
		let (c, tex0) = decode(&ram, hdr).unwrap();
		let m = &c.mesh;
		eprintln!("class {hdr:#x}: {} verts {} faces joints {} metal {} flat {} colour_start {} tex0 {tex0:x?}", m.positions.len(), m.faces.len(), c.joints, c.metal.len(), c.flat.len(), c.colour_start);
		let mut keys: HashMap<u32, usize> = HashMap::new();
		for (k, _) in &m.faces {
			*keys.entry(*k).or_default() += 1;
		}
		eprintln!("face keys {keys:x?}");
		if let Ok(path) = std::env::var("RC3_GEOMETRY_OUT") {
			let mut mesh = String::new();
			for (key, face) in &m.faces {
				let xyz = face.map(|i| m.positions[i as usize]);
				mesh.push_str(&format!("{key} {xyz:?}\n"));
			}
			std::fs::write(path, mesh).unwrap();
		}
		let maxj = c.skin.iter().flat_map(|s| s.joints.iter().zip(&s.weights).filter(|(_, w)| **w != 0.0).map(|(j, _)| *j)).max();
		let wsum_bad = c.skin.iter().filter(|s| (s.weights.iter().sum::<f32>() - 1.0).abs() > 0.02).count();
		eprintln!("max joint used {maxj:?}, skins with weight sum != 1: {wsum_bad}");
		let edge = |ps: &[[f32; 3]], f: &[u32; 3]| -> f32 {
			(0..3).map(|i| { let (a, b) = (ps[f[i] as usize], ps[f[(i + 1) % 3] as usize]); ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() }).fold(0.0, f32::max)
		};
		let bind_max = m.faces.iter().map(|(_, f)| edge(&m.positions, f)).fold(0.0, f32::max);
		eprintln!("bind longest edge {bind_max:.3}");
		let a = crate::addrs::Addrs::find(&ram).expect("camera block");
		let core = a.core_base(&ram).unwrap();
		let t = MobyAddrs::find(&ram, a.basis, core).unwrap().read(&ram, core).unwrap();
		let list = read_list(&ram, t.records(), core);
		for r in list.iter().filter(|r| r.class == hdr) {
			let Some(pose) = r.pose.as_ref() else { eprintln!("rec {:#x}: no pose", r.addr); continue };
			let (ps, _) = rac_formats::anim::skin(&c, pose);
			let mut long: Vec<(f32, usize)> = m.faces.iter().enumerate().map(|(i, (_, f))| (edge(&ps, f) / edge(&m.positions, f).max(1e-3), i)).collect();
			long.sort_by(|x, y| y.0.total_cmp(&x.0));
			let over = long.iter().filter(|x| x.0 > 3.0).count();
			eprintln!("rec {:#x} pose {} joints, faces stretched > 3x: {over}, worst {:?}", r.addr, pose.len(), &long[..4.min(long.len())]);
			for &(_, i) in long.iter().take(3) {
				let f = m.faces[i].1;
				eprintln!("  face {i} key {:#x} skins {:?}", m.faces[i].0, f.map(|v| (c.skin[v as usize].joints, c.skin[v as usize].weights)));
			}
		}
	}

	/// [b15 P, review m7] Moved TEX0 words never decode a stamp's first sighting (a half-copied weapon); they decode when the stamp
	/// is unchanged, and the debounce decodes a stable new stamp once.
	#[test]
	fn moved_words_wait_for_a_settling_stamp() {
		use crate::weapon_stamp::debounce;
		// Field 1: the stamp changes while the words moved: no decode. Field 2: the same new stamp: the debounce decodes.
		let (mut stored, mut pending) = (1u64, None);
		let (same, p) = debounce(stored, pending, 2, 1);
		pending = p;
		assert!(!decode_now(2 != stored, same, true));
		let (same, p) = debounce(stored, pending, 2, 2);
		pending = p;
		assert!(decode_now(2 != stored, same, true));
		stored = 2;
		// Settled: the words moving alone decode (a texture swap), nothing moving does not.
		let (same, _) = debounce(stored, None, 2, 3);
		assert!(decode_now(false, same, true) && !decode_now(false, same, false));
		// A stamp still streaming (a new value each field) never decodes, words moved or not.
		let (mut pend, mut n) = (None, 0);
		for f in 0..6u64 {
			let (same, p) = debounce(stored, pend, 10 + f, f);
			pend = p;
			n += decode_now(true, same, true) as u32;
		}
		assert_eq!(n, 0);
	}
}
