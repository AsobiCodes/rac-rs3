//! [PC] TEST ONLY: the test server's renderer made once more on the same device, for another shader folder (`RAC_WGSL_DIR`). The device's store of
//! shaders and pipelines (viewer/registry.rs) stays, so only what the new texts change is built. Without the server nothing is kept here.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

struct Kept {
	instance: wgpu::Instance,
	adapter: wgpu::Adapter,
	device: wgpu::Device,
	queue: wgpu::Queue,
	bindless: bool,
	multi: bool,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
type Jobs = std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>;
/// The way to the window's own thread: only there a surface can be made for it.
static WINDOW: Mutex<Option<Jobs>> = Mutex::new(None);
static AGAIN: AtomicBool = AtomicBool::new(false);

/// A renderer is being made for the second time.
pub(in crate::viewer) fn under_way() -> bool {
	AGAIN.load(Ordering::Acquire)
}

pub(super) fn window_thread(jobs: &Jobs) {
	if crate::serve::on() { *WINDOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(jobs.clone()); }
}

/// The window's device: device_plan.rs, or the one of the renderer before.
pub(super) fn device(instance: &wgpu::Instance, adapter: &wgpu::Adapter, optional: wgpu::Features) -> (wgpu::Device, wgpu::Queue, bool, bool) {
	let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
	if let Some(k) = kept.as_ref().filter(|_| under_way()) {
		return (k.device.clone(), k.queue.clone(), k.bindless, k.multi);
	}
	let (device, queue, p) = super::device_plan::open(adapter, optional);
	if crate::serve::on() {
		*kept = Some(Kept { instance: instance.clone(), adapter: adapter.clone(), device: device.clone(), queue: queue.clone(), bindless: p.bindless, multi: p.multi });
	}
	(device, queue, p.bindless, p.multi)
}

impl Gpu {
	/// Everything of this renderer goes, a new one is made on the same device and window.
	pub fn again(self) -> Gpu {
		let t = std::time::Instant::now();
		let window = self.window.clone();
		let (instance, adapter, device) = {
			let k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
			let k = k.as_ref().expect("the test server keeps its device");
			(k.instance.clone(), k.adapter.clone(), k.device.clone())
		};
		self.presenter.flush();
		let _ = crate::viewer::gpu_lost::poll(&device, wgpu::PollType::wait_indefinitely());
		drop(self);
		let _ = crate::viewer::gpu_lost::poll(&device, wgpu::PollType::wait_indefinitely());
		AGAIN.store(true, Ordering::Release);
		let jobs = WINDOW.lock().unwrap_or_else(|e| e.into_inner()).clone().expect("the window's thread");
		let (tx, rx) = std::sync::mpsc::channel();
		let (i, w, j) = (instance.clone(), window.clone(), jobs.clone());
		let _ = jobs.send(Box::new(move || {
			let _ = tx.send((i.create_surface(w.clone()), crate::viewer::fgen::present::SurfaceRoute::new(&w, j)));
		}));
		let (surface, route) = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("the window's thread answers");
		eprintln!("serve: surface made by the window's thread");
		let g = Self::from_adapter(window, (instance, surface.expect("window surface"), adapter), Some(route));
		AGAIN.store(false, Ordering::Release);
		eprintln!("serve: renderer made again in {:.1} s", t.elapsed().as_secs_f32());
		g
	}
}
