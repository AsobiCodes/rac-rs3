//! [PC] R&C3's Mods tab rows (build 17 item 10; R&C2's `modern_rows_game.rs` mods part + `mods_page.rs`): "Texture packs" (the launcher's
//! Textures master tick, key `texpacks_load`) and one On / Off row per installed texture pack (`texpack_<id>`, PCSX2 packs too), on the
//! game-neutral `texpack::store::Store` (the launcher's `active.txt`) so the launcher and the game agree. They need no loader and apply
//! at the next planet (the engine re-reads `active.txt` at each level load, texpack.rs). [b32 OM] Script mods (OmniLoader, omni_bind.rs): "Load mods" (`mods_load`, Master::Mods) and one On / Off row
//! per mod (`mod_<id>`), applied at the next start; greyed with a reason when the loader library is missing or the mod needs game hooks R&C3
//! does not have yet (its manifest lists `hooks`). The table is built once per menu build; `live_menu` rebuilds it when the mods folder changed.
//! WIRE: modern_menu.rs adds a tab (id "mods", title `T_MODS`) with the section `section()`; its `get` / `set` call
//! `get_row(id)` / `set_row(id, v)` first (None / false = not one of these rows); `live_menu(build)` wraps the table build.
use crate::opt_rows::{row, NO, TOG};
use rac_engine::texpack::active::Master;
use rac_engine::texpack::store::Store;
use rac_engine::ui::{Cost, UiSection, T5};
use std::sync::Mutex;

pub const T_MODS: T5 = ["Mods", "Mods", "Mods", "Mods", "Mod"];
const S_PACKS: T5 = ["Texture packs", "Packs de textures", "Texturpakete", "Paquetes de texturas", "Pacchetti di texture"];
const TEXPACKS_LOAD: &str = "texpacks_load";
const TEXPACK_: &str = "texpack_";
const NEXT_PLANET: T5 = ["Next planet for scenery. Restart for HUD art.", "D\u{e9}cor : prochaine plan\u{e8}te. HUD : red\u{e9}marrage.", "Umgebung ab dem n\u{e4}chsten Planeten, HUD nach Neustart.", "Escenario: pr\u{f3}ximo planeta. HUD: tras reiniciar.", "Scenario: prossimo pianeta. HUD: dopo un riavvio."];
const PACKS_DESC: T5 = [
		"Use the selected texture packs. Travel to reload scenery textures. Restart the game to reload HUD and menu artwork.",
	"Utilise les packs de textures activ\u{e9}s ci-dessous, y compris ceux faits pour PCSX2. Le d\u{e9}cor change \u{e0} la prochaine plan\u{e8}te, le HUD et les menus apr\u{e8}s un red\u{e9}marrage.",
	"Verwendet die unten eingeschalteten Texturpakete, auch solche f\u{fc}r PCSX2. Die Umgebung \u{e4}ndert sich ab dem n\u{e4}chsten Planeten, HUD und Men\u{fc}s nach einem Neustart.",
	"Usa los paquetes de texturas activados abajo, tambi\u{e9}n los hechos para PCSX2. El escenario cambia en el pr\u{f3}ximo planeta; el HUD y los men\u{fa}s, tras reiniciar.",
	"Usa i pacchetti di texture attivati qui sotto, anche quelli fatti per PCSX2. Lo scenario cambia al prossimo pianeta, HUD e menu dopo un riavvio.",
];
const PACK_DESC: T5 = [
		"Use this pack when Texture packs is on. Travel to reload scenery textures. Restart for HUD and menus.",
	"Utilise ce pack de textures d\u{e8}s la prochaine plan\u{e8}te (si Packs de textures est sur Oui). HUD et menus : apr\u{e8}s un red\u{e9}marrage.",
	"Verwendet dieses Texturpaket ab dem n\u{e4}chsten Planeten (wenn Texturpakete Ein ist). HUD und Men\u{fc}s nach einem Neustart.",
	"Usa este paquete de texturas desde el pr\u{f3}ximo planeta (si Paquetes de texturas est\u{e1} en S\u{ed}). HUD y men\u{fa}s: tras reiniciar.",
	"Usa questo pacchetto di texture dal prossimo pianeta (se Pacchetti di texture \u{e8} su S\u{ec}). HUD e menu: dopo un riavvio.",
];
const NO_PACKS: T5 = [
	"No texture pack in the mods folder",
	"Aucun pack de textures dans le dossier mods",
	"Kein Texturpaket im Ordner mods",
	"Ning\u{fa}n paquete de texturas en la carpeta mods",
	"Nessun pacchetto di texture nella cartella mods",
];

const LOAD_MODS: T5 = ["Load mods", "Charger les mods", "Mods laden", "Cargar mods", "Carica mod"];
const S_MODS: T5 = ["Script mods", "Mods de script", "Skript-Mods", "Mods de script", "Mod di script"];
const NEXT_START: T5 = ["Applies at the next start", "S'applique au prochain d\u{e9}marrage", "Gilt ab dem n\u{e4}chsten Start", "Se aplica en el pr\u{f3}ximo inicio", "Si applica al prossimo avvio"];
const MASTER_DESC: T5 = [
	"Turns every script mod on or off. The mods below choose which ones run.",
	"Active ou coupe tous les mods de script. Les mods ci-dessous choisissent lesquels tournent.",
	"Schaltet alle Skript-Mods ein oder aus. Die Mods darunter bestimmen, welche laufen.",
	"Activa o desactiva todos los mods de script. Los mods de abajo eligen cu\u{e1}les se ejecutan.",
	"Attiva o disattiva tutti i mod di script. I mod qui sotto scelgono quali vengono eseguiti.",
];
const MOD_DESC: T5 = [
	"Runs this script mod from the next start on (when Load mods is On).",
	"Lance ce mod de script d\u{e8}s le prochain d\u{e9}marrage (si Charger les mods est sur Oui).",
	"Startet diesen Skript-Mod ab dem n\u{e4}chsten Start (wenn Mods laden Ein ist).",
	"Ejecuta este mod de script desde el pr\u{f3}ximo inicio (si Cargar mods est\u{e1} en S\u{ed}).",
	"Esegue questo mod di script dal prossimo avvio (se Carica mod \u{e8} su S\u{ec}).",
];
const NEEDS_HOOKS: T5 = [
	"Not available: needs game hooks R&C3 does not have yet",
	"Indisponible : demande des hooks que R&C3 n'a pas encore",
	"Nicht verf\u{fc}gbar: braucht Spiel-Hooks, die R&C3 noch nicht hat",
	"No disponible: necesita hooks que R&C3 a\u{fa}n no tiene",
	"Non disponibile: servono hook che R&C3 non ha ancora",
];
const MODS_: &str = "mod_";
const MODS_LOAD: &str = "mods_load";

/// One installed texture pack.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PackRow {
	pub id: String,
	pub name: String,
	pub on: bool,
}

/// The installed texture packs of a store, in the store's order.
pub fn packs(store: &Store) -> Vec<PackRow> {
	store.mods.iter().filter(|m| Master::of_kind(&m.kind) == Master::Textures).map(|m| PackRow { id: m.id.clone(), name: m.name.clone(), on: store.is_on(&m.id) }).collect()
}

/// [b32 OM] The installed script / native mods of a store: (id, name, folder).
pub fn script_mods(store: &Store) -> Vec<(String, String, String)> {
	store.mods.iter().filter(|m| Master::of_kind(&m.kind) == Master::Mods).map(|m| (m.id.clone(), m.name.clone(), m.folder.clone())).collect()
}

/// Grey only required hooks missing from the PAL binding. Optional hooks can be absent.
pub fn manifest_needs_hooks(text: &str) -> bool {
	use rac_engine::omni::json::parse;
	let Ok(j) = parse(text) else { return false };
	let Some(required) = j.get("hooks") else { return false };
	let Ok(binding) = parse(crate::omni_bind::BINDING) else { return !required.arr().is_empty() };
	let Some(hooks) = binding.get("hooks") else { return !required.arr().is_empty() };
	required.arr().iter().any(|entry| {
		let Some(id) = entry.str().or_else(|| entry.get("id")?.str()) else { return true };
		!hooks.arr().iter().any(|h| {
			h.get("id").and_then(|v| v.str()) == Some(id)
				|| h.get("name").and_then(|v| v.str()) == Some(id)
				|| h.get("aliases").is_some_and(|a| a.arr().iter().any(|v| v.str() == Some(id)))
		})
	})
}

fn needs_hooks(store: &Store, folder: &str) -> bool {
	let dir = store.root.join(folder);
	["omni-mod.json", "openrac-mod.json"].iter().map(|f| dir.join(f)).find(|p| p.is_file()).and_then(|p| std::fs::read_to_string(p).ok()).is_some_and(|t| manifest_needs_hooks(&t))
}

/// The mods folder as a store (None outside an install without `RAC_MODS_DIR`).
pub fn load() -> Option<Store> {
	rac_engine::texpack::mods::mods_root().map(|r| Store::load(&r))
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn store() -> std::sync::MutexGuard<'static, Option<Store>> {
	STORE.lock().unwrap_or_else(|e| e.into_inner())
}

fn leak(s: String) -> &'static str {
	Box::leak(s.into_boxed_str())
}

/// The Mods tab's section (built once per menu build): the master and one row per pack; with no pack installed the master is greyed
/// with a note and keeps its value (grey-out rule).
pub fn section() -> UiSection {
	let loaded = load();
	let list = loaded.as_ref().map(packs).unwrap_or_default();
	let mut rows = Vec::new();
	let ready = loaded.is_some() && rac_engine::omni::game_ext::loader_available();
	// Without the loader beside the exe there are no script mods: the page shows texture packs only.
	if ready {
		let mut load = row(MODS_LOAD, TOG, LOAD_MODS, MASTER_DESC, NO, 1, Cost::None, None);
		load.note = Some(NEXT_START);
		rac_engine::ui::live::set_dim(load.id, false);
		rows.push(load);
	}
	if let Some(st) = loaded.as_ref().filter(|_| ready) {
		for (id, name, folder) in script_mods(st) {
			let (name, hooks) = (leak(name), needs_hooks(st, &folder));
			let mut r = row(leak(format!("{MODS_}{id}")), TOG, [name; 5], MOD_DESC, NO, 0, Cost::None, None);
			r.note = Some(if hooks { NEEDS_HOOKS } else { NEXT_START });
			rac_engine::ui::live::set_dim(r.id, hooks);
			rows.push(r);
		}
	}
	crate::omni_options::append(&mut rows);
	let mut master = row(TEXPACKS_LOAD, TOG, S_PACKS, PACKS_DESC, NO, 1, Cost::None, None);
	master.note = Some(if list.is_empty() { NO_PACKS } else { NEXT_PLANET });
	rac_engine::ui::live::set_dim(master.id, list.is_empty());
	rows.push(master);
	for m in list {
		let name = leak(m.name.clone());
		let mut r = row(leak(format!("{TEXPACK_}{}", m.id)), TOG, [name; 5], PACK_DESC, NO, 0, Cost::None, None);
		r.note = Some(NEXT_PLANET);
		rac_engine::ui::live::set_dim(r.id, false);
		rows.push(r);
	}
	*store() = loaded;
	UiSection { title: if ready { S_MODS } else { S_PACKS }, rows: Box::leak(rows.into_boxed_slice()) }
}

/// `get` of the Mods tab's rows (None = not one of them).
pub fn get_row(id: &str) -> Option<i32> {
	if let Some(v) = crate::omni_options::value(id) { return Some(v); }
	let g = store();
	if id == TEXPACKS_LOAD {
		return Some(g.as_ref().is_none_or(|s| s.masters.is_on(Master::Textures)) as i32);
	}
	if id == MODS_LOAD {
		return Some(g.as_ref().is_none_or(|s| s.masters.is_on(Master::Mods)) as i32);
	}
	let id = id.strip_prefix(TEXPACK_).or_else(|| id.strip_prefix(MODS_))?;
	Some(g.as_ref().is_some_and(|s| s.is_on(id)) as i32)
}

/// `set` of the Mods tab's rows; false = not one of them. Writes `active.txt` at once.
pub fn set_row(id: &str, v: i32) -> bool {
	if crate::omni_options::set(id, v) { return true; }
	let (master, script_master) = (id == TEXPACKS_LOAD, id == MODS_LOAD);
	let script = id.starts_with(MODS_) && !script_master;
	let Some(pack) = (if master || script_master { Some("") } else { id.strip_prefix(TEXPACK_).or_else(|| id.strip_prefix(MODS_)) }) else { return false };
	if (script || script_master) && !rac_engine::omni::game_ext::loader_available() {
		return true; // greyed: writes nothing
	}
	let mut g = store();
	let Some(s) = g.as_mut() else { return true };
	let r = if master || script_master {
		s.masters.set(if master { Master::Textures } else { Master::Mods }, v != 0);
		s.save()
	} else {
		s.set_mod(pack, v != 0);
		s.save()
	};
	if let Err(e) = r {
		eprintln!("rac3: mods: cannot save {id}: {e}");
	}
	drop(g);
	// [b18 R2, review 17 B n1] Our own write changes no row: the menu keeps its table (a launcher edit still rebuilds it).
	if let Some((stamp, _, _)) = LIVE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
		*stamp = cheap_stamp();
	}
	true
}

/// A change test of the mods folder, no manifest parsed: `active.txt` and every entry's name, kind and modified time (as R&C2's
/// `cheap_stamp`). Only a changed number makes `live_menu` pay for a `Store::load`.
fn cheap_stamp() -> u64 {
	use std::hash::{Hash, Hasher};
	let mut h = std::collections::hash_map::DefaultHasher::new();
	crate::mods_omni::mods_running().hash(&mut h);
	if let Some(root) = rac_engine::texpack::mods::mods_root() {
		let one = |p: &std::path::Path| std::fs::metadata(p).ok().map(|m| (m.len(), m.is_dir(), m.modified().ok()));
		one(&rac_engine::texpack::mods::active_file(&root)).hash(&mut h);
		let mut names: Vec<_> = std::fs::read_dir(&root).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
		names.sort();
		for p in names {
			if matches!(p.file_name().and_then(|s| s.to_str()), Some("settings.json" | "settings.json.tmp" | "settings.json.bak" | "active.txt.bak" | "status.json")) { continue; }
			p.file_name().hash(&mut h);
			one(&p).hash(&mut h);
			if p.is_dir() {
				for f in ["mod.json","omni-mod.json","openrac-mod.json"] { one(&p.join(f)).hash(&mut h); }
			}
		}
	}
	h.finish()
}

type Live = Option<(u64, std::time::Instant, &'static rac_engine::ui::UiMenu)>;
static LIVE: Mutex<Live> = Mutex::new(None);

/// The modern menu's table: built on the first ask, rebuilt (`build`) when the mods folder changed; looked at every 2 s at most.
pub fn live_menu(build: impl FnOnce() -> &'static rac_engine::ui::UiMenu) -> &'static rac_engine::ui::UiMenu {
	let mut g = LIVE.lock().unwrap_or_else(|e| e.into_inner());
	let now = std::time::Instant::now();
	if let Some((stamp, at, m)) = g.as_mut() {
		if at.elapsed() < std::time::Duration::from_secs(2) {
			return m;
		}
		*at = now;
		let st = cheap_stamp();
		if st == *stamp {
			return m;
		}
		let menu = build();
		*g = Some((st, now, menu));
		return menu;
	}
	let st = cheap_stamp();
	let menu = build();
	*g = Some((st, now, menu));
	menu
}

#[cfg(test)]
mod tests {
	use super::*;

	fn tmp(name: &str) -> std::path::PathBuf {
		let d = std::env::temp_dir().join(format!("rac3_mods_rows_{name}_{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&d);
		std::fs::create_dir_all(&d).unwrap();
		d
	}

	/// A PCSX2 pack (mod.json kind "textures", the launcher's import) is listed and switched in the launcher's format.
	#[test]
	fn a_texture_pack_is_listed_and_switched() {
		let root = tmp("packs");
		std::fs::create_dir_all(root.join("hd").join("textures")).unwrap();
		std::fs::write(root.join("hd").join("mod.json"), r#"{"format":1,"id":"hd","name":"HD pack","kind":"textures","serials":["SCES-52456"],"source":"pcsx2"}"#).unwrap();
		let mut s = Store::load(&root);
		let p = packs(&s);
		assert_eq!(p.iter().map(|m| (m.id.as_str(), m.name.as_str(), m.on)).collect::<Vec<_>>(), [("hd", "HD pack", false)]);
		s.set_mod("hd", true);
		s.masters.set(Master::Textures, false);
		s.save().unwrap();
		let again = Store::load(&root);
		assert!(packs(&again)[0].on && !again.masters.is_on(Master::Textures));
		assert!(std::fs::read_to_string(root.join("active.txt")).unwrap().contains("hd"));
		let _ = std::fs::remove_dir_all(&root);
	}

	#[test]
	fn a_manifest_with_hooks_is_greyed() {
		assert!(manifest_needs_hooks(r#"{"id":"a","hooks":["rac1.x"]}"#));
		assert!(!manifest_needs_hooks(r#"{"id":"a","hooks":[],"optional_hooks":["rac1.x"]}"#));
		assert!(!manifest_needs_hooks(r#"{"id":"a"}"#));
	}

	#[test]
	fn a_script_mod_is_listed_and_switched() {
		let root = tmp("script");
		std::fs::create_dir_all(root.join("hello")).unwrap();
		std::fs::write(root.join("hello").join("omni-mod.json"), r#"{"id":"hello","name":"Hello","type":"script","hooks":[]}"#).unwrap();
		let mut s = Store::load(&root);
		assert_eq!(script_mods(&s).iter().map(|m| (m.0.as_str(), m.1.as_str())).collect::<Vec<_>>(), [("hello", "Hello")]);
		s.set_mod("hello", true);
		s.save().unwrap();
		assert!(Store::load(&root).is_on("hello") && !needs_hooks(&s, "hello"));
		let _ = std::fs::remove_dir_all(&root);
	}

	#[test]
	fn other_rows_are_not_ours() {
		assert!(!set_row("water", 1));
		assert_eq!(get_row("water"), None);
	}
}
