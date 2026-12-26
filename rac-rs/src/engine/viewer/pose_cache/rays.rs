//! [PC] The coarse shell of lean.rs for the rays alone (RAC_TUNE ray_shell=1). A detailed body that stays whole for the draw (metal packets, no
//! skin, under lean_min) went to the ray scene with its whole hull: at Kerwan's gate 26 such bodies are 2 MB of corners that are copied, compared,
//! measured and built again in every picture. Shadows and reflections need no more than the shell: its corners are corners of the body itself,
//! wherever the pose has them.
use rac_formats::mobies::MobyClass;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};

pub struct Rays {
	/// Corners the body must have.
	pub corners: usize,
	pub at: Vec<usize>,
	pub faces: Vec<(u32, [u32; 3])>,
}
/// Filled by the worker; None inside = the class stays whole.
type Made = Arc<OnceLock<Option<Arc<Rays>>>>;
static KNOWN: Mutex<Option<HashMap<usize, (Weak<MobyClass>, Made)>>> = Mutex::new(None);

/// `scale` = how large the body stands in the world. None = the whole body: switched off, too small, still being made, or hardly fewer corners.
pub fn form(class: &Arc<MobyClass>, scale: f32) -> Option<Arc<Rays>> {
	let n = class.mesh.positions.len();
	if crate::devtune::f32("ray_shell", 0.) < 0.5 || n < crate::devtune::f32("ray_shell_min", 6000.) as usize { return None; }
	let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
	let known = known.get_or_insert_default();
	let key = Arc::as_ptr(class) as usize;
	// The weak owner keeps the address from being given to another class.
	if let Some((_, made)) = known.get(&key).filter(|k| k.0.as_ptr() == Arc::as_ptr(class)) {
		return made.get().cloned().flatten();
	}
	known.retain(|_, k| k.0.strong_count() > 0);
	let made = Made::default();
	known.insert(key, (Arc::downgrade(class), made.clone()));
	let class = class.clone();
	// A door or a ship is looked at from as near as a figure: cells never larger than this many metres.
	let most = crate::devtune::f32("ray_shell_cell", 0.03) / scale.abs().max(1e-6);
	drop(std::thread::Builder::new().name("ray-shell".into()).spawn(move || {
		let t = std::time::Instant::now();
		let (at, faces) = super::lean::shell(&class, most);
		let fewer = at.len() * 3 < n * 2 && !faces.is_empty();
		eprintln!("ray_shell: {n} vertices, {} faces: {} corners, {} faces for the rays{}, {} ms", class.mesh.faces.len(), at.len(), faces.len(), if fewer { "" } else { ", stays whole" }, t.elapsed().as_millis());
		let _ = made.set(fewer.then(|| Arc::new(Rays { corners: n, at, faces })));
	}));
	None
}
