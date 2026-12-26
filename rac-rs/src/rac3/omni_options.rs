//! Loaded scripts can expose the same live switches and choices as R&C1.
//! Only values approved by the loader are available to the menu.
use rac_engine::omni::{live_settings, modset, plugins};
use rac_engine::ui::{Cost, UiRow};
use std::sync::Mutex;

static SETTINGS: Mutex<Vec<(&'static str, modset::SetRow)>> = Mutex::new(Vec::new());
const PREFIX: &str = "omni_setting_";

/// Dynamic menu rows use static strings. Intern them once even if the
/// launcher refreshes the directory while the game stays open.
fn name(text: &str) -> &'static str {
	use std::{collections::HashSet, sync::LazyLock};
	static NAMES: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Default::default);
	let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
	if let Some(&known) = names.get(text) { return known; }
	let owned: &'static str = Box::leak(text.to_owned().into_boxed_str());
	names.insert(owned);
	owned
}

pub fn append(rows: &mut Vec<UiRow>) {
	let mods = live_settings::loaded();
	let mut settings = SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
	settings.clear();
	for m in mods {
		for attr in m.settings {
			let Some(r) = modset::row(&m.id, &attr, attr.get("value")) else { continue };
			let id = name(&format!("{PREFIX}{}_{}_{}", m.id.len(), m.id, r.key));
			if settings.iter().any(|(key,_)| *key == id) { continue; }
			let desc = attr.get("description").and_then(|v| v.str()).unwrap_or(&m.id);
			let label = attr.get("name").and_then(|v| v.str()).unwrap_or(&r.name);
			let values: Vec<_> = r.values.iter().map(|(_,v)| [name(v);5]).collect();
			let default = modset::row(&m.id, &attr, None).map_or(0, |v| v.cur as i32);
			rows.push(crate::opt_rows::row(id, crate::opt_rows::CH, [name(label);5], [name(desc);5],
				Box::leak(values.into_boxed_slice()), default, Cost::None, None));
			settings.push((id,r));
		}
	}
}

pub fn value(id: &str) -> Option<i32> {
	if !id.starts_with(PREFIX) { return None; }
	let settings = SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
	settings.iter().find(|(k,_)| *k == id).map(|(_,r)| r.cur as i32)
}

pub fn set(id: &str, index: i32) -> bool {
	if !id.starts_with(PREFIX) { return false; }
	let mut settings = SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
	let Some((_,r)) = settings.iter_mut().find(|(k,_)| *k == id) else { return true };
	let Some((value,_)) = r.values.get(index as usize) else { return true };
	let Some(root) = rac_engine::texpack::mods::mods_root() else { return true };
	if r.cur == index as usize { return true; }
	let mut doc = plugins::read_settings(&root);
	plugins::set_value(&mut doc, &r.mod_id, &r.key, value.clone());
	if let Err(err) = plugins::write_settings(&root, &doc) {
		eprintln!("rac3: couldn't save script setting {id}: {err}");
		return true;
	}
	live_settings::queue(&r.mod_id, &r.key, &value.to_text());
	r.cur = index as usize;
	true
}
