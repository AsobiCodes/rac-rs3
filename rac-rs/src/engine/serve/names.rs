//! Which `RAC_TUNE` names an order can really change (test server only): `devtune::f32` reports every question here. A name asked while the
//! renderer was made and never since went into finished shaders or pipelines: a new value would change nothing, so the order says so.
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Copy, Default)]
struct Seen {
	boot: bool,
	live: bool,
	/// Asked while a level was loaded or taken into the renderer.
	load: bool,
	/// The order it was last asked in.
	order: u64,
}

static LOADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static TAKES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A level load on worker threads: what they ask while this lives belongs to the load.
pub struct Load;
impl Load {
	pub fn begin() -> Load {
		LOADS.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
		Load
	}
}
impl Drop for Load {
	fn drop(&mut self) {
		LOADS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
	}
}
/// The window takes a loaded level (true) / is through with it.
pub fn taking(v: bool) {
	TAKES.store(v, std::sync::atomic::Ordering::Release);
}
fn in_load() -> bool {
	use std::sync::atomic::Ordering::Acquire;
	TAKES.load(Acquire) || LOADS.load(Acquire) > 0 && !matches!(std::thread::current().name(), Some("main" | "studio-render" | "ee"))
}

static SEEN: Mutex<Option<HashMap<String, Seen>>> = Mutex::new(None);

pub fn asked(name: &str) {
	let g = super::generation();
	let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
	let m = s.get_or_insert_with(HashMap::new);
	if !m.contains_key(name) {
		m.insert(name.to_string(), Seen::default());
	}
	let Some(e) = m.get_mut(name) else { return };
	e.load |= in_load();
	if g == 0 { e.boot = true } else { (e.live, e.order) = (true, g) }
}

fn names(list: &str) -> impl Iterator<Item = &str> {
	list.split(',').filter_map(|p| p.split_once('=')).map(|(k, _)| k.trim())
}

/// The names of `list` that were read only while the renderer was made (known after one order).
pub fn only_at_start(list: &str) -> Vec<String> {
	let s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
	let Some(m) = s.as_ref() else { return Vec::new() };
	if !m.values().any(|e| e.live) {
		return Vec::new();
	}
	names(list).filter(|n| m.get(*n).is_some_and(|e| e.boot && !e.live)).map(str::to_string).collect()
}

/// The names with another value in `b` than in `a` that a level load reads.
pub fn load_differs(a: &str, b: &str) -> Vec<String> {
	let table = |l: &str| l.split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect::<HashMap<_, _>>();
	let (a, b) = (table(a), table(b));
	let s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
	let mut n: Vec<String> = a.keys().chain(b.keys()).filter(|k| a.get(*k) != b.get(*k) && s.as_ref().and_then(|m| m.get(*k)).is_some_and(|e| e.load)).cloned().collect();
	n.sort();
	n.dedup();
	n
}

/// After an order: the names of `list` nobody asked for in it.
pub fn not_asked(list: &str) -> Vec<String> {
	let g = super::generation();
	let s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
	names(list).filter(|n| !s.as_ref().and_then(|m| m.get(*n)).is_some_and(|e| e.order == g)).map(str::to_string).collect()
}
