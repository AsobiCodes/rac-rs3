//! [b71 A] Weapon upgrade reveal (the engine's `viewer::reveal`, as R&C1 v0.7.1 / R&C2 v0.4.1) on R&C3.
//! A mod with versions of its own (Arsenal Mastery) decides itself which rise is one (engine `omni::rises`): then neither the slot map, which it
//! gives back to the game with every pause, nor retail's scene nor a log line starts anything.
//! Trigger without one [C arsenal.rs / ach.rs]: the slot map byte 0x1425c0 + family base holds the family's current upgrade record, so a
//! rise of its version (V1 -> V2 ...) in play is a level-up. Other mods may also log `rac.upgrade <name> <from> <to>` (engine `reveal::event`); a line repeating a shown rise is dropped.
//! Model: the item record's model class (+0x10, `modern2_grid::model_class`) read from the disc's equipment directory, the
//! reader the vendor turntable uses (`vendor_model.rs`), on a loader thread. The game thread holds while the reveal plays,
//! bounded by LOAD_WAIT + DURATION: it never waits on the window.
//! [b73 U] (corrected: was "R&C3 has no retail upgrade scene") A level-up in play runs retail's own upgrade scene (game mode 8,
//! `upgrade/scene.rs`) and the slot map takes the new record only at its end, so the reveal starts the field mode 8 begins
//! (the family whose XP reached its threshold) and covers the scene while retail finishes it underneath (no hold), then holds
//! gameplay for the tail, as R&C2. The rise inside the scene is that reveal's own and is not shown again. A rise with no
//! scene (a vendor purchase) and the mods' lines keep the old start, held from the start. The reveal draws over every Modern
//! page (`reveal::cover_ui`).
#[allow(dead_code)]
#[path = "vendor_model.rs"]
pub(crate) mod disc_model;
mod pulse;
mod parts;
mod scene;
pub(crate) mod big;
mod big_trial;
pub(crate) mod attachments;

use crate::arsenal::{self, ALL};
use rac_engine::omni::rises::Rises;
use rac_engine::viewer::{reveal, Gpu};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const OWNED: u32 = 0x14_2ca0;
const XP: u32 = 0x14_2de0;
const REC: u32 = 0xf0;
/// The longest the game waits for the model before the reveal is dropped.
const LOAD_WAIT: Duration = Duration::from_secs(3);
/// Fields at one level before a rise counts (a level load or a save load changes the slots in its first fields).
const STEADY: u32 = 100;
const N: usize = ALL.len();

type Asset = (rac_formats::mesh::Mesh, std::collections::HashMap<u32, rac_formats::level::Texture>);

struct Show {
	copy: Option<[String; 3]>,
	family: usize,
	levels: [u8; 2],
	class: u16,
	made: Instant,
	field: u64,
	start: Option<Instant>,
	asset: Arc<OnceLock<Option<Asset>>>,
	loading: bool,
	/// Retail's upgrade scene runs under the reveal: the game is not held until it ends.
	first_full: Option<u64>,
	scene: bool,
	/// [061] The big scene of this change (a baked clip); None = the plain reveal.
	big: Option<big::Big>,
    // Retire the scene at the first return of gameplay submissions.
    hud_left: bool,
}

pub(crate) fn orbit_busy() -> bool { ACTIVE.load(Ordering::Acquire) }
static ACTIVE: AtomicBool = AtomicBool::new(false);
static SHOW: Mutex<Option<Show>> = Mutex::new(None);

/// `RAC3_UPGRADE_TEST=field,family` (find-out runs): a V1 -> V2 reveal of that family (`arsenal::ALL` index, name or key) at
/// that field; the game is not held and the presentation time follows the fields (50 a second), so field pictures show it.
fn test() -> Option<(u64, usize)> {
	static T: OnceLock<Option<(u64, usize)>> = OnceLock::new();
	*T.get_or_init(|| {
		let v = std::env::var("RAC3_UPGRADE_TEST").ok()?;
		let (f, w) = v.split_once(',')?;
		Some((f.trim().parse().ok()?, w.trim().parse().ok().filter(|&i: &usize| i < N).or_else(|| family_of(w))?))
	})
}

fn squash(s: &str) -> String {
	s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

/// A mod's weapon name: the family name in any case / spacing ("plasma_whip", "Plasma Whip"), its effect key ("whip",
/// "wfx_whip"), "ryno", or an item record id ("0x7f", "127").
fn family_of(name: &str) -> Option<usize> {
	let n = squash(name);
	let n = n.strip_prefix("wfx").unwrap_or(&n);
	if let Some(i) = ALL.iter().position(|f| squash(f.name) == n || f.key.strip_prefix("wfx_") == Some(n)) {
		return Some(i);
	}
	if n == "ryno" {
		return ALL.iter().position(|f| f.base == 0x97);
	}
	let id = name.trim().strip_prefix("0x").map_or_else(|| name.trim().parse().ok(), |h| u32::from_str_radix(h, 16).ok())?;
	let (f, _) = arsenal::record(id)?;
	ALL.iter().position(|x| x.base == f.base)
}

/// The family's version (1-based) when owned, else 0.
fn version(ram: &[u8], f: &arsenal::Family) -> u8 {
	if ram.get((OWNED + u32::from(f.base)) as usize).copied().unwrap_or(0) == 0 {
		return 0;
	}
	arsenal::current(ram, f.base.into()).map_or(0, |(_, v)| v)
}

/// The model class of the family at version `v` (its record), else of its first record.
fn class_of(ram: &[u8], table: &mut u32, family: usize, v: u8) -> Option<u16> {
	if *table == 0 || !crate::modern2_grid::refill_table_ok(ram, *table) {
		*table = crate::modern2_grid::find_table(ram)?;
	}
	let f = &ALL[family];
	let rec = f.records.get(usize::from(v.max(1)) - 1).copied().filter(|&r| r != 0).unwrap_or(f.base);
	crate::modern2_grid::model_class(ram, *table + REC * u32::from(rec))
		.or_else(|| crate::modern2_grid::model_class(ram, *table + REC * u32::from(f.base)))
}

/// What a mod with levels of its own says of a weapon (arsenal::own): its level, the damage as the page writes it, the full magazine.
#[derive(Clone, Copy)]
pub(super) struct Page {
	version: u8,
	level: u32,
	power: f32,
	max: u32,
}

fn page(ram: &[u8], table: u32, family: usize) -> Option<Page> {
	let base = u32::from(ALL[family].base);
	let (rec, own) = arsenal::own(base)?;
	let level = rac_engine::omni::hud_items::get(base)?.label.parse().ok()?;
	Some(Page { version: own.version, level, power: crate::sk_wp::own_power(ram, table + REC * rec, base, &own)?, max: own.max })
}

/// Test feed `x` (debug_keys.rs): the weapon in hand, else the first owned one, reaches the experience of its next level. Without any weapon it gives
/// the first one at V1 and lets the game take it out: the console plays its scene only for the weapon that is really held (our notes).
pub(crate) fn due_now(ram: &mut [u8]) {
	let mut t = 0;
	if !ALL.iter().any(|f| version(ram, f) > 0) {
		let base = u32::from(ALL[0].base);
		ram[(OWNED + base) as usize] = 1;
		ram[(0x14_25c0 + base) as usize] = base as u8;
		for (a, v) in [(crate::weapon_keys::RING1, base), (0x14_27f0 + 4 * base as usize, 10)] {
			crate::debug_keys::wr(ram, a, v as i32);
		}
		crate::pick_item::ask(base);
		eprintln!("upgrade: test: {} given", ALL[0].name);
		return;
	}
	let family = arsenal::held(ram).map(|(f, _)| f).or_else(|| ALL.iter().find(|f| matches!(version(ram, f), 1..=4)));
	let (Some(f), Some(table)) = (family, table(ram, &mut t)) else {
		eprintln!("upgrade: test: nothing is due (weapon {:?}, item table {t:#x})", family.map(|f| f.name));
		return;
	};
	let slot = u32::from(ram[(0x14_25c0 + u32::from(f.base)) as usize]);
	let top = crate::debug_keys::rd(ram, (table + REC * slot + 0x68) as usize);
	if top > 0 {
		crate::debug_keys::wr(ram, (XP + 4 * u32::from(f.base)) as usize, top << 5);
		eprintln!("upgrade: test: {} is due", f.name);
	}
}

struct Watch {
	gear: Option<crate::scene_draw::gear::Ring>,
	versions: [u8; N],
	/// The rises a mod with versions of its own tells of.
	rises: Rises<N>,
	/// Fields since a mod last spoke of the family; for STEADY fields after it a change of the slot map is the mod's hand-over.
	silent: [u32; N],
	/// The mod's numbers in the last field without a rise: the "before" of the card.
	before: [Option<Page>; N],
	level: u32,
	steady: u32,
	table: u32,
	/// The last rise shown (family, to, when): a mod line for the same rise is not shown twice.
	last: Option<(usize, u8, Instant)>,
	tested: bool,
	/// [b73 U] The game mode word (retail's upgrade scene = mode 8) and whether the last field was in that scene.
	mode: Option<scene::Mode>,
	upgrading: bool,
}

static WATCH: Mutex<Watch> =
	Mutex::new(Watch { gear: None, versions: [0; N], rises: Rises::new(), silent: [u32::MAX; N], before: [None; N], level: u32::MAX, steady: 0, table: 0, last: None, tested: false, mode: None, upgrading: false });

// Snapshot the destination item before the slot map catches up with mode 8.
// PAL records hold the item name at +4 and the award sentence at +0xd0.
fn orbit_copy(ram: &[u8], table: u32, family: usize, to: u8) -> Option<[String; 3]> {
	use crate::pause_root::{draw, rd};
	if !draw::enabled() || !crate::modern2_grid::refill_table_ok(ram, table) { return None; }
	let slot = *ALL.get(family)?.records.get(usize::from(to.checked_sub(1)?))?;
	if slot == 0 { return None; }
	let rec = table + REC * u32::from(slot);
	let (bank, n) = draw::active_bank(ram)?;
	let text = |id| crate::modern2_ms::long_text(ram, bank, n, id);
	let msg = rd(ram, rec + 0xd0)?;
	let body = (msg != 0).then(|| text(msg)).flatten().or_else(|| text(rd(ram, rec + 4)?))?;
	Some([text(0x412)?, body, crate::l10n::word(&crate::l10n::LV)])
}

fn begin(family: usize, levels: [u8; 2], class: u16, field: u64, scene: bool, copy: Option<[String; 3]>, big: Option<big::Big>, audio: Option<&mut rac_engine::audio::Audio>) {
	eprintln!("upgrade: {} {} -> {} class {class:#x} field {field} scene {scene}", ALL[family].name, levels[0], levels[1]);
	if let (Some(a), true) = (audio, big.is_none()) {
		reveal::play_cue(a, parts::pattern(family), 1.0);
	}
	*SHOW.lock().unwrap_or_else(|e| e.into_inner()) =
		Some(Show { family, levels, class, copy, made: Instant::now(), field, start: None, asset: Arc::default(), loading: false, first_full: None, scene, big, hud_left: false });
	ACTIVE.store(true, Ordering::Release);
}

/// The item table, found again when the cached one no longer holds.
fn table(ram: &[u8], cached: &mut u32) -> Option<u32> {
	if *cached == 0 || !crate::modern2_grid::refill_table_ok(ram, *cached) {
		*cached = crate::modern2_grid::find_table(ram)?;
	}
	Some(*cached)
}

/// Game thread, after each field: find a rise (or a mod's line), start the reveal, and hold the game while it plays.
pub fn field(ram: &[u8], field: u64, audio: Option<&mut rac_engine::audio::Audio>, quit: &AtomicBool) {
	let modern = crate::modern2_style::style().modern();
	let mut w = WATCH.lock().unwrap_or_else(|e| e.into_inner());
	let level = crate::addrs::u32_at(ram, crate::addrs::CUR_LEVEL).unwrap_or(u32::MAX);
	let now: [u8; N] = std::array::from_fn(|i| version(ram, &ALL[i]));
	if level != w.level {
		(w.level, w.steady) = (level, 0);
	}
	let upgrading = w.mode.get_or_insert_with(scene::Mode::default).upgrading(ram, level);
	let entered = upgrading && !w.upgrading;
	w.upgrading = upgrading;
	if let Some(s) = SHOW.lock().unwrap_or_else(|e| e.into_inner()).as_mut().filter(|s| s.scene && !upgrading) {
		s.scene = false; // retail's scene is over: the tail is held
		eprintln!("upgrade: retail scene over at field {field}");
	}
	let own: [_; N] = std::array::from_fn(|i| arsenal::own(ALL[i].base.into()).map(|(_, own)| own));
	w.rises.field(&own, &std::array::from_fn(|i| crate::addrs::u32_at(ram, XP + 4 * u32::from(ALL[i].base)).unwrap_or(0)));
	w.silent = std::array::from_fn(|i| if own[i].is_some() { 0 } else { w.silent[i].saturating_add(1) });
	let changed: Vec<usize> = (0..N).filter(|&i| now[i] != w.versions[i] && own[i].is_none()).collect();
	// A rise inside retail's scene is the scene's own commit (shown from the scene's start), never a second reveal.
	let shown = |w: &Watch, i: usize, to: u8| w.last.is_some_and(|(f, t, at)| f == i && t == to && at.elapsed() < Duration::from_secs(20));
	let rise = match changed[..] {
		[i] if w.steady >= STEADY && w.versions[i] >= 1 && now[i] == w.versions[i] + 1 && w.silent[i] > STEADY && !upgrading && !shown(&w, i, now[i]) => {
			Some((i, [w.versions[i], now[i]]))
		}
		_ => None,
	};
	if !changed.is_empty() && rise.is_none() && !(upgrading && changed.len() == 1) {
		w.steady = 0; // several families at once = a load, not play
	}
	w.versions = now;
	let t = w.table;
	let ready = |i: usize| t != 0 || own[i].is_some_and(|o| o.hit.is_some()); // the finished damage needs no item table
	w.before = std::array::from_fn(|i| if w.rises.owes(i) { w.before[i] } else { ready(i).then(|| page(ram, t, i)).flatten() });
	if !modern {
		w.rises.drop_all();
	}
	w.steady = w.steady.saturating_add(1);
	let test = test().filter(|&(at, _)| !w.tested && field >= at);
	// With the new HUD, do not consume a second award until it can win arbitration.
	let defer = crate::native_hud::enabled() && crate::modern2_style::orbit() && modern;
	let event = if defer || ACTIVE.load(Ordering::Acquire) { None } else { reveal::next_event() };
	if ACTIVE.load(Ordering::Acquire) || !modern {
		drop(w);
		if big::field(audio, quit, upgrading) { return; }
		hold(quit);
		return;
	}
	let mut cached = w.table;
	let due = if entered { table(ram, &mut cached).and_then(|t| scene::due(ram, t, |i| own[i].is_some())) } else { None };
	w.table = cached;
	if entered && due.is_none() {
		eprintln!("upgrade: retail mode 8 at field {field} without a due weapon (no reveal)");
	}
	let wished = big_trial::due(ram, w.steady, &mut w.table);
	// A mod's rise waits for the game to be played: one that comes with a pause is shown after it.
	let plays = crate::omni_bind::mode(ram) == Some(crate::omni_bind::MODE_PLAY);
	if plays && !upgrading && rac_engine::devtune::f32("gear_warm", 0.) > 0.5 {
		let known = w.table;
		w.gear.get_or_insert_with(Default::default).offer(ram, field, known);
	}
	let award = if wished.is_some() {
		wished
	} else if let Some((_, i)) = test {
		w.tested = true;
		Some((i, [1, 2]))
	} else if let Some(d) = due.or(rise) {
		w.rises.shown(d.0);
		Some(d)
	} else if let Some(r) = plays.then(|| w.rises.next()).flatten() {
		Some(r)
	} else if let Some((name, from, to)) = event.or_else(|| if defer { reveal::next_event() } else { None }) {
		family_of(&name).filter(|&i| own[i].is_none() && !shown(&w, i, to)).map(|i| (i, [from, to]))
	} else {
		None
	};
	let Some((i, levels)) = award else {
		big::ahead(ram, &mut w.table);
		return;
	};
	let scene = due.is_some() && test.is_none();
	let mut table = w.table;
	let class = class_of(ram, &mut table, i, levels[1]);
	let after = page(ram, table, i).filter(|p| p.version == levels[1]);
	let own = after.map(|a| (w.before[i].filter(|b| b.level < a.level), a));
	let big = class.and_then(|c| {
		let mut clip = |from: u8| big::Big::of(class_of(ram, &mut table, i, from)?, c, levels[1], || big::text(ram, table, i, levels, own));
		// Two versions at once: the clip of the last step when there is none of both; the card says the first and the last.
		clip(levels[0]).or_else(|| clip(levels[1].checked_sub(1).filter(|&v| v > levels[0])?))
	});
	w.table = table;
	w.last = Some((i, levels[1], Instant::now()));
	drop(w);
	match class {
		Some(class) => begin(i, levels, class, field, scene, orbit_copy(ram, table, i, levels[1]), big, audio),
		None => eprintln!("upgrade: {} {} -> {}: no item table / model class", ALL[i].name, levels[0], levels[1]),
	}
	if big::on() { return; }
	hold(quit);
}

/// The end of the show (the window starts the clock when the model is up; until then LOAD_WAIT bounds it); None = no show.
/// (end, the latest it can be, retail's scene runs).
fn show_end() -> Option<(Instant, Instant, bool)> {
	let s = SHOW.lock().unwrap_or_else(|e| e.into_inner());
	let s = s.as_ref()?;
	let d = Duration::from_secs_f32(reveal::DURATION);
	Some((s.start.unwrap_or(s.made + LOAD_WAIT) + d, s.made + LOAD_WAIT + d, s.scene))
}

/// Hold the game thread while a reveal plays (not in a test run; not while retail's own scene runs under it). Bounded: the
/// model gets LOAD_WAIT, the show DURATION (the engine's shared loop `reveal::wait_tail`).
fn hold(quit: &AtomicBool) {
	if test().is_some() || !ACTIVE.load(Ordering::Acquire) {
		return;
	}
	let Some((_, bound, false)) = show_end() else { return };
	let held = reveal::wait_tail(bound, quit, || {
		ACTIVE.load(Ordering::Acquire) && show_end().is_some_and(|(end, _, scene)| !scene && Instant::now() < end)
	});
	if show_end().is_none_or(|(end, _, scene)| !scene && Instant::now() >= end) {
		ACTIVE.store(false, Ordering::Release);
	}
	if held {
		eprintln!("upgrade: game resumed");
	}
}

/// `Texture` has no Clone here; the scene may need the model again after a new scene during the show.
fn copy((mesh, textures): &Asset) -> Asset {
	let textures = textures.iter().map(|(&k, t)| (k, rac_formats::level::Texture { w: t.w, h: t.h, rgba: t.rgba.clone() })).collect();
	(mesh.clone(), textures)
}

fn end(slot: &mut Option<Show>) {
	*slot = None;
	rac_engine::viewer::levelup::dismiss();
	ACTIVE.store(false, Ordering::Release);
	reveal::dismiss();
}

/// Window thread, before the draw: load the model, add it to the scene and hand the frame to the engine's reveal.
pub(crate) fn awaiting_model(field: u64) -> bool {
    orbit_busy() && SHOW.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        .is_some_and(|s| s.scene && field > s.field && s.start.is_none())
}

pub fn frame(g: &mut Gpu, iso: &str, field: u64, full: bool) {
	if big::frame(g, iso, field) { return; }
	reveal::cover_ui(true); // [b73 U] the reveal stays over the Modern pages (the vendor after a Mega purchase), the previews and mods
	if !ACTIVE.load(Ordering::Acquire) {
		reveal::dismiss();
		return;
	}
	let mut slot = SHOW.lock().unwrap_or_else(|e| e.into_inner());
	let Some(s) = slot.as_mut() else {
		reveal::dismiss();
		return;
	};
    // A PAL mode-8 tail already paints the gameplay HUD. End the model
    // when this submission returns after the model-only phase. The mode
    // itself stays active longer and is still used for award accounting.
    if s.scene && crate::retail_ui::locked(field) && field > s.field {
        if !crate::retail_ui::play_panels(field) {
            s.hud_left = true;
        } else if s.hud_left {
            return end(&mut slot);
        }
    }
    if !s.loading {
		s.loading = true;
		let (cell, path, class) = (s.asset.clone(), iso.to_owned(), s.class);
		let spawned = std::thread::Builder::new().name("upgrade-model".into()).spawn(move || {
			let _ = cell.set(disc_model::Reader::open(&path).and_then(|mut r| r.any(class)));
		});
		if spawned.is_err() {
			let _ = s.asset.set(disc_model::Reader::open(iso).and_then(|mut r| r.any(s.class)));
		}
	}
    // Mode switches at the end of the last gameplay field. The first
    // reveal must not consume that picture's HUD at t=0.
    if s.scene && field <= s.field && crate::native_hud::enabled() && crate::modern2_style::orbit() {
        reveal::dismiss();
        return;
    }
    let Some(loaded) = s.asset.get() else {
        // Keep this field's own gameplay and HUD during model I/O.
        if s.scene && crate::retail_ui::locked(field) { reveal::dismiss(); }
		if s.made.elapsed() > LOAD_WAIT {
			eprintln!("upgrade: model {:#x} not loaded in time", s.class);
			end(&mut slot);
		}
		return;
	};
	let Some(asset) = loaded.as_ref() else {
		eprintln!("upgrade: no disc model for class {:#x}", s.class);
		return end(&mut slot);
	};
	if s.start.is_none() && s.made.elapsed() > LOAD_WAIT {
		return end(&mut slot);
	}
	let Some(id) = g.ensure_reveal_model(s.class, || Some(copy(asset))) else {
		eprintln!("upgrade: no scene for class {:#x}", s.class);
		return end(&mut slot);
	};
	let start = *s.start.get_or_insert_with(Instant::now);
	let t = if test().is_some() { field.saturating_sub(s.field) as f32 / 50.0 } else { start.elapsed().as_secs_f32() };
	// Do not hand over to the empty first full-size PAL scene buffer,
    // including subsequent redraws of that same buffer. Keep animating
    // the native reveal while the GS changes mode, with a bounded tail.
    let orbit_scene = s.scene && crate::native_hud::enabled() && crate::modern2_style::orbit();
    if full && orbit_scene { s.first_full.get_or_insert(field); }
    // A slow capture can outlast the wall-clock reveal while PAL is
    // still presenting mode 8. Keep the native model until mode exit.
    let locked_scene = orbit_scene && crate::retail_ui::locked(field);
    let bridging = locked_scene || (orbit_scene && s.first_full.is_none_or(|f| field <= f)
        && t < reveal::DURATION + 1.);
    if t >= reveal::DURATION && !bridging {
		return end(&mut slot);
	}
    let t = if locked_scene {
        // Game fields determine progress even during a slow capture.
        (0.65 + field.saturating_sub(s.field) as f32 / 50. * 1.65).min(reveal::DURATION - 0.45)
    }
        else if orbit_scene { t.clamp(0.10, reveal::DURATION - 0.18) } else { t };
    let (family, levels) = (s.family, s.levels);
	// Item models stand along -Y with +X up, as R&C2's gadgets.
	reveal::present(id, ALL[family].name, levels, |[x, y, z]| [-y, x, z], t, || parts::assembly(family, levels[1]));
	if crate::pause_root::draw::configured() { reveal::orbit::select(crate::pause_root::draw::enabled(), s.copy.as_ref()); }
    if locked_scene && s.hud_left {
        pulse::paint(g, field.saturating_sub(s.field) as f32 / 50.);
    }
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Find-out (RAC3_ISO): the box of every equipment model, to pick the reveal basis (which axis is the barrel).
	#[test]
	fn upgrade_model_axes() {
		let Some(iso) = std::env::var("RAC3_ISO").ok() else { return };
		let mut r = disc_model::Reader::open(&iso).unwrap();
		for class in 1..0x1000u16 {
			let Some((mesh, _)) = r.load(class) else { continue };
			let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
			for p in &mesh.positions {
				for i in 0..3 {
					lo[i] = lo[i].min(p[i]);
					hi[i] = hi[i].max(p[i]);
				}
			}
			println!("model {class:#x} faces {} x {:.2}..{:.2} y {:.2}..{:.2} z {:.2}..{:.2}", mesh.faces.len(), lo[0], hi[0], lo[1], hi[1], lo[2], hi[2]);
		}
	}

	#[test]
	fn mod_names_find_their_family() {
		assert_eq!(family_of("plasma_whip"), ALL.iter().position(|f| f.base == 0x7f));
		assert_eq!(family_of("Shock Blaster"), Some(0));
		assert_eq!(family_of("wfx_storm"), Some(1));
		assert_eq!(family_of("ryno"), ALL.iter().position(|f| f.base == 0x97));
		assert_eq!(family_of("0x28"), Some(0));
		assert_eq!(family_of("qwack-o-ray"), ALL.iter().position(|f| f.base == 0x8f));
		assert!(family_of("wrench").is_none());
	}
}
