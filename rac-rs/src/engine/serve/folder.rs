//! The shader folder of an order (`RAC_WGSL_DIR`): was the renderer made with other texts than the folder holds now? A folder fills itself with the
//! built-in texts of the modules it has no file for (devtune.rs): those files do not count.
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

type Texts = BTreeMap<String, u64>;
static WRITTEN: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());
static MADE_WITH: Mutex<Option<Texts>> = Mutex::new(None);

fn hash(b: &[u8]) -> u64 {
	let mut h = std::collections::hash_map::DefaultHasher::new();
	b.hash(&mut h);
	h.finish()
}

/// devtune.rs wrote the built-in text there.
pub fn written(path: &Path, text: &[u8]) {
	if super::on() {
		WRITTEN.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_path_buf(), hash(text));
	}
}

fn texts() -> Texts {
	let Some(d) = std::env::var_os("RAC_WGSL_DIR") else { return Texts::new() };
	let own = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
	let files = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "wgsl"));
	files
		.filter_map(|p| {
			let h = hash(&std::fs::read(&p).ok()?);
			(own.get(&p) != Some(&h)).then(|| (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), h))
		})
		.collect()
}

/// The first renderer stands: it was made with the folder of the start line.
pub fn first() {
	*MADE_WITH.lock().unwrap_or_else(|e| e.into_inner()) = Some(texts());
}

/// The switches of an order are set: must the renderer be made again for it? The answer counts as done.
pub fn changed() -> bool {
	let now = texts();
	let mut old = MADE_WITH.lock().unwrap_or_else(|e| e.into_inner());
	let c = old.as_ref() != Some(&now);
	if c {
		let names: Vec<_> = now.keys().filter(|k| old.as_ref().is_none_or(|o| o.get(*k) != now.get(*k))).cloned().collect();
		eprintln!("serve: other shader texts: {}", if names.is_empty() { "the built-in ones".into() } else { names.join(" ") });
	}
	*old = Some(now);
	c
}

/// Is the folder another one than the renderer's? (an order that goes on in a standing game cannot have it)
pub fn differs() -> bool {
	MADE_WITH.lock().unwrap_or_else(|e| e.into_inner()).as_ref() != Some(&texts())
}
