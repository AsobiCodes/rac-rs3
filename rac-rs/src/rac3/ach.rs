//! [PC] [b25 A] R&C3's achievements (R&C1 / R&C2 parity; the engine half is `engine/achievements.rs`: unlock file, toast, F6 list).
//! This file is the list (`DEFS`), the detector (`read`, retail RAM, read only) and the game-thread / window hooks.
//! Every trigger below was read in saved states, PAL SCES-524.56,
//! game-wide data below 0x1d6000 (same address on every level):
//! - [C] level word `CUR_LEVEL` 0x1d545c (the planet table `planets.rs`): planets / areas visited = the levels the player stood in for
//!   30 fields; the set is kept in `<player>/rac3_visited.txt` (retail keeps no visited flags we could confirm).
//! - [C] bolts in hand: i32 at 0x142660.
//!   Spent bolts go down again, so these entries are "hold N bolts" (once reached they stay unlocked).
//! - [C] weapons: owned byte 0x142ca0 + item for the 15 base records of the item table (item = V1 record, 8 records per weapon:
//!   0x27 .. 0x97 step 8, `our notes`; the 16-weapon state owns exactly these 15 + 0x11, an R&C2 leftover that is NOT counted).
//! - [C] weapon level: slot map byte 0x1425c0 + item = the current record; V2 of the Shock Blaster is 0x28, so
//!   level = record - item + 1 (the pause page's "LV 2").
//! Not here, nothing confirmable in the dumps: skill points, titanium bolts, vid-comic completion, arena wins, gadgets other than the
//! two the game starts with, story flags.
use rac_engine::achievements::{AchPack, Def, Grade, Reading};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub static PACK: AchPack = AchPack { game: "rac3", defs: &DEFS, read, icons: Some(&crate::achievement_icons::SET) };

use Grade::{Bronze as B, Gold as G, Silver as S};

const fn t(id: &'static str, name: &'static str, desc: &'static str, grade: Grade, max: u32) -> Def {
	Def { id, name, desc, grade, hidden: false, max, platinum: false }
}

#[derive(Clone, Copy)]
enum Kind {
	/// Stood in this level.
	Level(u32),
	/// Distinct planet / area levels visited (levels 1..=29 of `planets.rs`).
	Planets(u32),
	/// Distinct Qwark vid-comic levels visited (30..=36).
	Comics(u32),
	/// Weapons owned.
	Owned(u32),
	/// Weapons above level 1.
	Upgraded(u32),
	/// A weapon at least at this level.
	Tier(u32),
	/// Bolts in hand.
	Bolts(u32),
	VisitSet(&'static [u32]),
	AtTier(u32, u32),
}
use Kind::*;

pub static DEFS: [Def; 35] = [
	Def { id: "galactic_hero", name: "Galactic Hero", desc: "Unlock every other achievement", grade: Grade::Platinum, hidden: false, max: 0, platinum: true },
	t("florana", "Fresh Off the Planet", "Travel to Florana", B, 0),
	t("phoenix", "Welcome Aboard", "Board the Starship Phoenix", B, 0),
	t("marcadia", "Marcadia Bound", "Travel to Marcadia", B, 0),
	t("daxx", "Daxx Marks the Spot", "Travel to Daxx", B, 0),
	t("arena", "Annihilation Nation", "Enter the Annihilation Nation arena", S, 0),
	t("space_tourist", "Space Tourist", "Visit 5 different places", B, 5),
	t("galaxy_hopper", "Galaxy Hopper", "Visit 12 different places", S, 12),
	t("across_galaxy", "Across the Galaxy", "Visit 24 different places", G, 24),
	t("qwark_fan", "Qwark Fan", "Play a Qwark vid-comic", B, 0),
	t("comic_reader", "Comic Reader", "Play 4 different vid-comics", S, 4),
	t("comic_collector", "Comic Collector", "Play all 7 vid-comic levels", G, 7),
	t("first_weapon", "Armed", "Get your first weapon", B, 0),
	t("armed_teeth", "Armed to the Teeth", "Own 4 weapons", B, 4),
	t("arms_dealer", "Arms Dealer", "Own 8 weapons", S, 8),
	t("full_arsenal", "Full Arsenal", "Own all 15 weapons", G, 15),
	t("level_up", "Level Up", "Level up a weapon", B, 0),
	t("upgrade_spree", "Upgrade Spree", "Level up 5 weapons", S, 5),
	t("veteran_weapon", "Veteran Weapon", "Take a weapon to level 5", S, 0),
	t("pocket_change", "Pocket Change", "Hold 1,000 bolts", B, 1_000),
	t("bolt_bag", "Bolt Bag", "Hold 10,000 bolts", B, 10_000),
	t("bolt_vault", "Bolt Vault", "Hold 50,000 bolts", S, 50_000),
	t("bolt_tycoon", "Bolt Tycoon", "Hold 100,000 bolts", G, 100_000),
	t("lava_halls", "Hot Foot", "Reach the lava halls", B, 0),
	t("space_battle", "Cleared for Takeoff", "Enter the space battle", B, 0),
	t("storm_city", "Under the Dome", "Reach the storm city's domes", B, 0),
	t("swamp", "Wet Feet", "Explore the swamp ruins", B, 0),
	t("club", "On the Dance Floor", "Visit the neon club", B, 0),
	t("metropolis", "City Limits", "Reach Metropolis", S, 0),
	t("first_stops", "First Stops", "Visit Veldin, Florana, the Phoenix and Marcadia", B, 4),
	t("water_tour", "Waterfront Tour", "Visit Florana, Daxx and the swamp ruins", S, 3),
	t("night_tour", "Night Shift", "Visit the neon club and the night city", S, 2),
	t("triple", "Triple Threat", "Raise 3 weapons to level 3 or higher", S, 3),
	t("veteran_team", "Old Favourites", "Raise 5 weapons to level 5 or higher", G, 5),
	t("versatile", "Versatile", "Level up 10 different weapons", G, 10),
];

/// Parallel to `DEFS` (a test holds the ids together).
static KINDS: [(&str, Kind); 35] = [
	("galactic_hero", Level(0)),
	("florana", Level(2)),
	("phoenix", Level(3)),
	("marcadia", Level(4)),
	("daxx", Level(5)),
	("arena", Level(6)),
	("space_tourist", Planets(5)),
	("galaxy_hopper", Planets(12)),
	("across_galaxy", Planets(24)),
	("qwark_fan", Comics(1)),
	("comic_reader", Comics(4)),
	("comic_collector", Comics(7)),
	("first_weapon", Owned(1)),
	("armed_teeth", Owned(4)),
	("arms_dealer", Owned(8)),
	("full_arsenal", Owned(15)),
	("level_up", Upgraded(1)),
	("upgrade_spree", Upgraded(5)),
	("veteran_weapon", Tier(5)),
	("pocket_change", Bolts(1_000)),
	("bolt_bag", Bolts(10_000)),
	("bolt_vault", Bolts(50_000)),
	("bolt_tycoon", Bolts(100_000)),
	("lava_halls", Level(7)),
	("space_battle", Level(12)),
	("storm_city", Level(14)),
	("swamp", Level(19)),
	("club", Level(21)),
	("metropolis", Level(26)),
	("first_stops", VisitSet(&[1, 2, 3, 4])),
	("water_tour", VisitSet(&[2, 5, 19])),
	("night_tour", VisitSet(&[21, 22])),
	("triple", AtTier(3, 3)),
	("veteran_team", AtTier(5, 5)),
	("versatile", Upgraded(10)),
];

const LEVEL: usize = 0x1d_545c;
const BOLTS: usize = 0x14_2660;
const OWNED: usize = 0x14_2ca0;
const SLOT: usize = 0x14_25c0;
const MIN_RAM: usize = 0x1d_6000;
/// The 15 base weapon records (V1), `our notes`.
const WEAPONS: [usize; 15] = [0x27, 0x2f, 0x37, 0x3f, 0x47, 0x4f, 0x57, 0x5f, 0x67, 0x6f, 0x77, 0x7f, 0x87, 0x8f, 0x97];
/// Fields a level must stay before it counts as visited (a trip's loading shows other level words for a moment).
const STAY: u32 = 30;

/// Levels visited (bit = level number), persisted in `rac3_visited.txt`.
static VISITED: AtomicU64 = AtomicU64::new(0);
static LOADED: AtomicU32 = AtomicU32::new(0);
/// What rac3_visited.txt holds.
static SAVED: AtomicU64 = AtomicU64::new(0);
/// The level word seen last and for how many fields.
static SEEN: AtomicU64 = AtomicU64::new(0);

/// Playable planet / area levels (`planets.rs`) below the vid-comics.
fn planet_mask() -> u64 {
	crate::planets::PLANETS.iter().filter(|p| p.level < 30).fold(0, |m, p| m | 1 << p.level)
}

fn comic_mask() -> u64 {
	(30..=36).fold(0u64, |m, l| m | 1 << l)
}

fn visit_progress(mask: u64, levels: &[u32]) -> Reading {
	count(levels.iter().filter(|&&l| mask & (1u64 << l) != 0).count() as u32, levels.len() as u32)
}

/// The detector. None while RAM is not a game (too short, level word out of range).
pub fn read(ram: &[u8]) -> Option<Vec<Reading>> {
	if ram.len() < MIN_RAM {
		return None;
	}
	let w = |a: usize| i32::from_le_bytes([ram[a], ram[a + 1], ram[a + 2], ram[a + 3]]);
	if !(1..=39).contains(&w(LEVEL)) {
		return None;
	}
	let (level, bolts) = (w(LEVEL) as u32, w(BOLTS).max(0) as u32);
	// [b26 R] Only levels that stayed STAY fields count (note_level); the current level is not counted at once.
	let _ = level;
	let mask = VISITED.load(Ordering::Relaxed);
	let map_ok = [1usize, 2, 3, 4, 5].iter().all(|&i| ram[SLOT + i] as usize == i);
	let owned: Vec<usize> = WEAPONS.iter().copied().filter(|&i| ram[OWNED + i] != 0).collect();
	let lv = |i: usize| if map_ok { crate::arsenal::version(ram, i as u32).map_or(1, usize::from) } else { 1 };
	let tiers: Vec<usize> = owned.iter().map(|&i| lv(i)).filter(|l| (1..=8).contains(l)).collect();
	let up = tiers.iter().filter(|&&l| l > 1).count() as u32;
	let top = tiers.iter().copied().max().unwrap_or(1) as u32;
	let (planets, comics) = ((mask & planet_mask()).count_ones(), (mask & comic_mask()).count_ones());
	Some(
		KINDS
			.iter()
			.map(|(_, k)| match *k {
				Level(0) => Reading::default(),
				Level(l) => cond(mask >> l & 1 != 0),
				Planets(g) => count(planets.min(g), g),
				Comics(g) => count(comics.min(g), g),
				Owned(g) => count((owned.len() as u32).min(g), g),
				Upgraded(g) => count(up.min(g), g),
				Tier(l) => cond(top >= l),
				VisitSet(levels) => visit_progress(mask, levels),
				AtTier(min, g) => count((tiers.iter().filter(|&&v| v >= min as usize).count() as u32).min(g), g),
				Bolts(g) => count(bolts.min(g), g),
			})
			.collect(),
	)
}

fn cond(met: bool) -> Reading {
	Reading { met, ..Reading::default() }
}

fn count(n: u32, goal: u32) -> Reading {
	Reading { met: n >= goal, progress: n, epoch: None }
}

fn file() -> std::path::PathBuf {
	rac_engine::pcopts::player_dir().join("rac3_visited.txt")
}

/// Takes the set of the file in, once. False: the file is there but could not be read (locked): nothing may be written over it, asked again.
fn load_visited() -> bool {
	if LOADED.load(Ordering::Relaxed) == 0 {
		match std::fs::read_to_string(file()) {
			Ok(s) => {
				let m = u64::from_str_radix(s.trim(), 16).unwrap_or(0);
				SAVED.store(m, Ordering::Relaxed);
				VISITED.fetch_or(m, Ordering::Relaxed);
			}
			Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData) => {}
			Err(_) => return false,
		}
		LOADED.store(1, Ordering::Relaxed);
	}
	true
}

/// Writes the set when it holds more than the file, whole or not at all.
fn save_visited() {
	let v = VISITED.load(Ordering::Relaxed);
	if SAVED.swap(v, Ordering::Relaxed) != v {
		let part = file().with_extension("txt.part");
		let _ = std::fs::write(&part, format!("{v:x}\n")).and_then(|()| std::fs::rename(&part, file()));
	}
}

/// One field of the level word: a level that stays `STAY` fields joins the visited set (true = the set changed).
fn note_level(level: u32, seen: &AtomicU64, visited: &AtomicU64) -> bool {
	let (last, n) = ((seen.load(Ordering::Relaxed) >> 32) as u32, seen.load(Ordering::Relaxed) as u32);
	let n = if last == level { n.saturating_add(1) } else { 0 };
	seen.store((level as u64) << 32 | n as u64, Ordering::Relaxed);
	n == STAY && (1..=39).contains(&level) && visited.fetch_or(1 << level, Ordering::Relaxed) & (1 << level) == 0
}

/// RAC3_STATE names a file that is not in the player's own folder (the F9 child loads the player's own quick save from there).
fn from_foreign_state() -> bool {
	static R: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*R.get_or_init(|| {
		let Some(v) = std::env::var_os("RAC3_STATE").filter(|v| !v.is_empty()) else { return false };
		let own = std::fs::canonicalize(rac_engine::pcopts::player_dir()).ok();
		let f = std::fs::canonicalize(&v).ok();
		!matches!((&own, &f), (Some(o), Some(f)) if f.starts_with(o))
	})
}

// [S41] No rule for "a state edited while it runs": Load Game puts all weapons of the save into RAM in one field, long before the level word
// moves, so the old rule (three weapons at once = a cheat) switched achievements off for everybody who loaded from the title (run_ACH_6).

/// Is the row "Achievements" on (default on; key `achievements=off`)?
pub fn enabled() -> bool {
	crate::opt_rows_ach::on(&crate::options::get())
}

/// The game thread's call every field after it ran (game.rs). 
pub fn field(ram: &[u8], field: u64) {
	let dbg = std::env::var_os("RAC3_DEBUG").is_some() || crate::opt_rows_p4::debug_on(&crate::options::get());
	let force = std::env::var_os("RAC3_ACH_FORCE").is_some(); // find-out runs: debug warp / travel feeds still count
	let scripted = std::env::var_os("RAC3_TRAVEL").is_some() || std::env::var_os("RAC3_DEBUGWARP").is_some();
	let why = if dbg { rac_engine::achievements::CheatCause::Debug } else { rac_engine::achievements::CheatCause::Other };
	// [b26 R] A session started from a state file outside the player's own folder is latched.
	let from_state = !force && from_foreign_state();
	rac_engine::achievements::note_cheats_why(dbg || from_state || (scripted && !force), false, why);
	if rac_engine::serve::first(field) <= 120 || !enabled() || ram.len() < MIN_RAM {
		return;
	}
	if !rac_engine::achievements::cheated() {
		let loaded = load_visited();
		let lvl = u32::from_le_bytes([ram[LEVEL], ram[LEVEL + 1], ram[LEVEL + 2], ram[LEVEL + 3]]);
		note_level(lvl, &SEEN, &VISITED);
		if loaded {
			save_visited();
		}
	}
	rac_engine::achievements::field(ram);
}

/// The window thread's HUD call: the toast, the F6 hint and list over the paused picture.
pub fn draw(hud: &mut Vec<rac_engine::overlay::Quad>, w: f32, h: f32, world: bool, field: u64) {
	use rac_engine::achievements as a;
	let modern = crate::modern2_style::style().modern();
	let paused = crate::menu_keys::paused() || crate::pause_root::up();
	// [S41] The page belongs to the pause root, whether or not a world picture stands under it: asked of `world`, one redraw without a camera
	// shut the list the moment it was opened. The root's own reader may miss a few redraws too (`GAP`).
	let ready = enabled() && modern && can_host();
	static MISSED: AtomicU32 = AtomicU32::new(0);
	let missed = if ready || !a::is_open() { 0 } else { MISSED.load(Ordering::Relaxed) + 1 };
	MISSED.store(missed, Ordering::Relaxed);
	let host = ready || (paused && (1..=GAP).contains(&missed));
	if modern && !host && a::is_open() {
		eprintln!("achievements: page closed at field {field}: root {} ready {} world {world}", crate::pause_root::up(), crate::pause_root::ready_for_extra());
		a::close();
	}
	a::set_hosted(host);
	if !enabled() {
		a::close();
		return;
	}
	// [S40] The pop-up waits until play is seen: a planet's entry unlocks at the travel request (the level word flips there), so its five
	// seconds used to run out behind the flight's loading page; the same behind a movie, a pause page, the vendor and the upgrade reveal.
	let covered = crate::orbit_passage::covered(field) || crate::orbit_passage::loading(field);
	a::hold_toast(!world || paused || covered || crate::upgrade::orbit_busy() || rac_engine::ui::is_open());
	a::draw(hud, w, h, paused && !crate::ps2_view::on() && (!modern || host || a::is_open()));
}

/// The window thread's key press: true = taken (F6 opens the list in the pause menu, its own keys while it is up).
pub fn key(k: winit::keyboard::KeyCode, repeat: bool) -> bool {
	if !enabled() || rac_engine::ui::is_open() { return false; }
	let allowed = if crate::modern2_style::style().modern() {
		rac_engine::achievements::is_open() || (rac_engine::achievements::hosted() && can_host())
	} else {
		crate::menu_keys::paused()
	};
	rac_engine::ui::kit::ach_page::key(k, true, repeat, allowed)
}

/// Redraws an open list outlives its pause root's reader.
const GAP: u32 = 8;

fn can_host() -> bool {
	crate::pause_root::up() && !rac_engine::ui::gpu::refused() && !rac_engine::ui::is_open()
		&& crate::pause_root::ready_for_extra()
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ram() -> Vec<u8> {
		let mut r = vec![0u8; MIN_RAM];
		r[LEVEL] = 1;
		for i in 1..=5 {
			r[SLOT + i] = i as u8;
		}
		r
	}
	fn get(r: &[u8], id: &str) -> Reading {
		read(r).unwrap()[DEFS.iter().position(|d| d.id == id).unwrap()]
	}

	#[test]
	fn the_current_level_is_not_counted_before_it_stays() {
		let mut r = ram();
		r[LEVEL] = 2;
		assert!(!get(&r, "florana").met, "VISITED is empty until the level stayed");
	}

	#[test]
	fn the_list_is_consistent() {
		assert_eq!(DEFS.len(), KINDS.len());
		for (d, (id, _)) in DEFS.iter().zip(&KINDS) {
			assert_eq!(d.id, *id);
		}
		let mut ids: Vec<_> = DEFS.iter().map(|d| d.id).collect();
		ids.sort();
		ids.dedup();
		assert_eq!(ids.len(), DEFS.len());
		assert_eq!(DEFS.iter().filter(|d| d.platinum).count(), 1);
		assert!(planet_mask().count_ones() >= 24 && comic_mask().count_ones() == 7);
	}

	#[test]
	fn a_fresh_game_unlocks_nothing_and_garbage_reads_none() {
		let mut r = ram();
		assert!(read(&r[..100]).is_none());
		assert!(read(&r).unwrap().iter().all(|x| !x.met));
		r[LEVEL] = 77;
		assert!(read(&r).is_none());
	}

	#[test]
	fn weapons_levels_and_bolts_of_the_users_save() {
		let mut r = ram();
		r[LEVEL] = 2;
		r[OWNED + 0x27] = 1;
		r[OWNED + 0x77] = 1;
		r[OWNED + 0x11] = 1; // an R&C2 leftover: not a weapon of the list
		r[SLOT + 0x27] = 0x28; // Shock Blaster V2
		r[BOLTS..BOLTS + 4].copy_from_slice(&13924i32.to_le_bytes());
		assert!(get(&r, "first_weapon").met && !get(&r, "armed_teeth").met && get(&r, "armed_teeth").progress == 2);
		assert!(get(&r, "level_up").met && !get(&r, "upgrade_spree").met && !get(&r, "veteran_weapon").met);
		assert!(get(&r, "pocket_change").met && get(&r, "bolt_bag").met && !get(&r, "bolt_vault").met && get(&r, "bolt_vault").progress == 13924);
		r[SLOT + 0x27] = 0x2b;
		assert!(get(&r, "veteran_weapon").met);
		r[SLOT + 2] = 9; // not a slot map: no level reading
		assert!(!get(&r, "level_up").met);
	}

	#[test]
	fn grouped_visits_require_every_distinct_stop() {
		for (_, kind) in KINDS {
			if let VisitSet(levels) = kind {
				let mask = levels.iter().fold(0u64, |m, &l| m | (1u64 << l));
				assert_eq!(mask.count_ones() as usize, levels.len());
				assert_eq!(mask & planet_mask(), mask);
				assert!(visit_progress(mask, levels).met);
				assert!(!visit_progress(! (1u64 << levels[0]), levels).met);
			}
		}
	}

	#[test]
	fn mastery_counts_only_owned_valid_tiers() {
		let mut r = ram();
		for &i in &WEAPONS[..5] {
			r[OWNED + i] = 1;
			r[SLOT + i] = (i + 4) as u8;
		}
		assert!(get(&r, "veteran_team").met);
		r[OWNED + WEAPONS[0]] = 0;
		r[SLOT + WEAPONS[1]] = 255;
		assert_eq!(get(&r, "veteran_team").progress, 3);
		assert!(get(&r, "triple").met);
		r[SLOT + 2] = 0;
		assert_eq!(get(&r, "triple").progress, 0);
	}

	#[test]
	fn a_level_counts_after_it_stays() {
		let (seen, vis) = (AtomicU64::new(0), AtomicU64::new(0));
		for _ in 0..STAY {
			assert!(!note_level(2, &seen, &vis));
		}
		assert!(note_level(2, &seen, &vis), "stayed");
		assert!(!note_level(2, &seen, &vis), "only once");
		for _ in 0..10 {
			note_level(3, &seen, &vis);
		}
		note_level(2, &seen, &vis);
		assert_eq!(vis.load(Ordering::Relaxed), 1 << 2, "a flicker through level 3 is no visit");
	}
}
