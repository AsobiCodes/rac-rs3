//! [PC] Presents on a worker thread (no retail counterpart; render path only, the picture is unchanged).
//!
//! `Queue::present` can block the calling thread until the GPU has finished the frame (seen on a laptop with NVIDIA Optimus,
//! where the driver copies the finished frame to the other adapter inside vkQueuePresentKHR): the CPU then prepares frame N+1
//! only after the GPU drew frame N, so frame time is CPU + GPU instead of max(CPU, GPU). The frame is submitted on the render
//! thread as before; only the `present` call moves here. Ordering is safe: the submit of frame N is already queued, and wgpu
//! serialises submit and present on its own queue lock, so frame N+1's `write_buffer`s and submit still run after frame N's.
//! At most one present is in flight: handing over the next frame first waits for the previous present (`flush`), and the
//! surface is flushed before it is reconfigured (resize) so wgpu never sees an acquired texture still outstanding.
//! Input latency: the game tick for frame N+1 no longer waits for the GPU to finish frame N, so a new frame shows input
//! sampled up to one frame later than the blocked version only when GPU-bound; CPU-bound it is the same or earlier.
//! The thread is on by default only on NVIDIA, where it was measured. Other drivers present inline (the old behaviour): a Windows
//! driver may show the frame through DXGI and need the window's thread inside vkQueuePresentKHR, while that thread waits for the
//! present (`flush`, the submit gate, or wgpu's queue lock that present holds, e.g. in the front end's level load right after the
//! first frame), and neither returns: GitHub #12, v0.3.0 white "Not Responding" window on an RX 9070 XT where v0.2.2 (inline) works.
//! RAC_PRESENT_THREAD=0 presents inline, =1 uses the thread on every GPU; RAC_PRESENT_LOG=1 prints the time spent inside present.
//!
//! [PC] Deferred submit: the render thread no longer waits for the frame's `enc-finish` jobs (`Cuts::take`, ~1.3 ms per
//! frame) nor runs the `submit` (~0.3 ms): `Presenter::present_frame` hands the unfinished parts to the present thread, which
//! collects them, submits and presents, while the render thread starts the next frame's game ticks and skinning (CPU only).
//! Ordering stays exact because every use of the queue from the render thread goes through `GatedQueue` (the `Gpu::queue` field):
//! its `Deref` waits until the pending submit has returned, so a `write_buffer` / `submit` of frame N+1 can never land before
//! the command buffers of frame N (wgpu applies `write_buffer`s at the next submit). RAC_SUBMIT_DEFER=0 submits inline (old).
use super::fgen::present::FrameImage;
use super::gpu::plan64::upload_limit;
use super::qdefer::{DeferredView, Pending, TexMeta, WriteList, staging::Staged, trace};
#[cfg(feature = "scene-winner")]
use super::qdefer::batch;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

mod scene;
mod cuts;

pub(super) struct Presenter {
	queue: wgpu::Queue,
	worker: Option<(mpsc::Sender<Task>, JoinHandle<()>)>,
	/// true while a frame is handed over and its present has not returned yet.
	busy: Arc<(Mutex<bool>, Condvar)>,
	gate: Arc<Gate>,
	defer: bool,
	/// [PC] The viewer's queue writes of the frame being built (qdefer.rs); the hand-over gives them to the present thread.
	pending: Arc<PendingWrites>,
	/// [PC] Whether `gated()` queues are deferring their writes (worker on, deferred submit, parallel finish, RAC_WRITE_DEFER).
	defer_writes: bool,
}

/// The writes of one frame, ready to apply to the wgpu queue.
type Writes = WriteList<wgpu::Buffer, wgpu::Texture>;
type PendingWrites = Pending<wgpu::Buffer, wgpu::Texture>;

/// What the present thread does for one frame: the unfinished command-buffer parts (in order) and the last buffer, to submit
/// first (None: already submitted), then the swapchain image to present.
struct Job {
	parts: Vec<mpsc::Receiver<wgpu::CommandBuffer>>,
	last: Option<wgpu::CommandBuffer>,
	/// true: submit the parts (and `last`); false: present only (`Presenter::present`).
	submit: bool,
	frame: FrameImage,
	/// [PC] ReShade add-on: where the frame's submit is split and the hook that runs there (`Cuts::split`).
	mid: Option<(usize, Hook)>,
	/// [PC] Overlay writes (gpu/ovwrite.rs) issued up to this frame's hand-over: `submit_parts` waits for exactly these.
	ov: u64,
	/// [PC] The render thread's queue writes up to this frame's hand-over (qdefer.rs), applied before the submit.
	writes: Option<Writes>,
	body: upload_limit::Frame,
}

/// [PC] ReShade add-on (gpu/reshade.rs): runs on the submitting thread between the two halves of a frame's submit.
pub(super) type Hook = Box<dyn FnOnce() + Send>;

fn counted(ok: bool) -> bool {
    static STRICT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    ok || !*STRICT.get_or_init(|| std::env::var("RAC_R8_PRESENT").is_ok_and(|v| v == "1"))
}

/// `queue.present` on the calling thread, with its start and length in the RAC_FRAME_CSV file.
fn present_timed(q: &wgpu::Queue, frame: FrameImage) {
    let Some(frame)=frame.submitted() else { return; };
	let t = Instant::now();
	if counted(frame.present(q)) { super::framecsv::present(t, t.elapsed().as_secs_f32() * 1000.0); }
}

/// Applies a frame's queue writes in call order (`Q` row of RAC_FRAME_CSV) and gives the emptied list back for reuse.
fn apply_writes(pending: &PendingWrites, q: &wgpu::Queue, mut w: Writes) {
	let t = Instant::now();
	w.apply_to(q, "present");
	super::framecsv::present_step('Q', t, t.elapsed().as_secs_f32() * 1000.0);
	pending.recycle(w);
}

/// The encoder split mode of `Cuts::new` (decided once).
fn cuts_mode() -> u8 {
	Cuts::new().mode
}

/// Submits `cmds`; with `mid` = (n, hook): the first n, then the hook, then the rest (the hook's work lands between them on the queue).
/// [PC] fgen: the frame's LAST submit goes through `frame` (our own Vulkan swapchain arms its semaphores there, fgen/present.rs).
fn submit_parts(q: &wgpu::Queue, mut cmds: Vec<wgpu::CommandBuffer>, mid: Option<(usize, Hook)>, ov: u64,
	frame: Option<&FrameImage>, mut body: upload_limit::Frame, worker: bool) {
	// The frame's overlay texture write (a helper thread's, see gpu/ovwrite.rs) must be staged before this submit executes it.
	{
		let _join = trace::event("q_overlay", "join", ov as usize);
		super::gpu::ovwrite::join_to(ov);
	}
	body.check(cmds.len());
	let last = |q: &wgpu::Queue, cmds: Vec<wgpu::CommandBuffer>| {
		let _submit = trace::event("q_submit", "last", cmds.len());
		match frame {
			Some(f) => f.submit_last(q, cmds),
			None => {
				q.submit(cmds);
			}
		}
	};
	let Some((n, hook)) = mid else {
		body.send(q, cmds, worker, |cmds| last(q, cmds));
		return;
	};
	let rest = cmds.split_off(n.min(cmds.len()));
	body.send(q, cmds, worker, |cmds| {
		let _submit = trace::event("q_submit", "before_hook", cmds.len());
		q.submit(cmds);
	});
	{
		let _hook = trace::event("q_hook", "reshade", 1);
		run_hook(hook);
	}
	last(q, rest);
}

/// Runs the ReShade hook under the GS capture's submit lock. The add-on's `flush_immediate` is a raw vkQueueSubmit on the window's queue
/// with no lock of its own, and ReShade's hooked vkQueueSubmit (the capture's submit, when it shares the window's device) flushes the same
/// immediate list: held across the hook, neither the capture's submit nor `configure_surface` can run inside it. The lock is the outermost
/// one on every path (the hook takes no other lock of ours; ReShade's own callbacks `on_init` / `on_destroy` take none).
fn run_hook(hook: Hook) {
	let _no_capture_submit = (crate::pack::get().capture_submit_lock)();
	hook();
}

#[cfg(test)]
mod tests {
	use std::sync::atomic::{AtomicBool, Ordering};
	use std::sync::Arc;

	/// While the hook runs, a second holder of the capture's submit lock (the capture thread's `submit`) waits for it to return.
	#[test]
	fn the_reshade_hook_runs_under_the_capture_submit_lock() {
		let other_in = Arc::new(AtomicBool::new(false));
		let (flag, seen) = (other_in.clone(), Arc::new(AtomicBool::new(true)));
		let seen2 = seen.clone();
		let (started_tx, started_rx) = std::sync::mpsc::channel();
		let hook: super::Hook = Box::new(move || {
			let f = flag.clone();
			let h = std::thread::spawn(move || {
				started_tx.send(()).unwrap();
				let _g = (crate::pack::get().capture_submit_lock)();
				f.store(true, Ordering::SeqCst);
			});
			started_rx.recv().unwrap();
			std::thread::sleep(std::time::Duration::from_millis(100));
			seen2.store(flag.load(Ordering::SeqCst), Ordering::SeqCst); // the other holder must not have got in yet
			drop(h);
		});
		super::run_hook(hook);
		assert!(!seen.load(Ordering::SeqCst), "the capture's submit entered while the ReShade hook ran");
		for _ in 0..200 {
			if other_in.load(Ordering::SeqCst) {
				return;
			}
			std::thread::sleep(std::time::Duration::from_millis(10));
		}
		panic!("the lock was not released after the hook");
	}

	fn gate() -> Arc<super::Gate> {
        Arc::new(super::Gate::new())
    }

	/// Runs `m.wait()` on a thread and gives its "returned" flag after `ms` milliseconds (only for checks that it has NOT returned:
	/// a slow machine can make those pass wrongly, never fail wrongly).
	fn waits_for(m: super::GateMark, ms: u64) -> (Arc<AtomicBool>, std::thread::JoinHandle<()>) {
		let returned = Arc::new(AtomicBool::new(false));
		let r = returned.clone();
		let h = std::thread::spawn(move || {
			m.wait();
			r.store(true, Ordering::SeqCst);
		});
		std::thread::sleep(std::time::Duration::from_millis(ms));
		(returned, h)
	}

	/// Needs a GPU (`cargo test write_in_a_build_scope -- --ignored`): a texture write that fails inside a build scope is reported to that
	/// scope (not listed for later), a failing one outside is listed and nothing reaches wgpu until the flush.
	#[test]
	#[ignore]
	fn write_in_a_build_scope_reaches_the_scope() {
		let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
		let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("adapter");
		let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("device");
		let q = super::GatedQueue { q: queue, gate: gate(), pending: Some(Arc::new(super::PendingWrites::default())), stage: false };
		let tex = device.create_texture(&wgpu::TextureDescriptor {
			label: Some("scope test"),
			size: wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: wgpu::TextureFormat::Rgba8Unorm,
			usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
			view_formats: &[],
		});
		let short = [0u8; 8]; // a 4 x 4 RGBA picture needs 64 bytes: wgpu rejects the write
		let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(16), rows_per_image: Some(4) };
		let size = wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 };
		let pending = q.pending.clone().unwrap();
		// Outside a scope: listed, wgpu has not seen it.
		q.write_texture(tex.as_image_copy(), &short, layout, size);
		assert!(pending.take().is_some(), "a write outside a scope is listed");
		// Inside: made at once, the scope gets the error, nothing is left in the list.
		let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
		{
			let _in = super::super::pipe_guard::InScope::enter();
			q.write_texture(tex.as_image_copy(), &short, layout, size);
		}
		let err = pollster::block_on(scope.pop());
		assert!(err.is_some(), "the failing write must be reported inside the scope");
		assert!(pending.take().is_none(), "a write inside a scope is not listed");
		// And a texture write is cancelled by its identity.
		q.write_texture(tex.as_image_copy(), &[0u8; 64], layout, size);
		q.cancel_texture_writes(&tex);
		assert!(pending.take().is_none());
	}

	/// A mark taken before a hand-over never waits for it (a helper must not wait on the frame being built); the counters are equal
	/// exactly when nothing is pending. No timing: `wait` is called on the test thread (a wrong wait would hang the test).
	#[test]
	fn a_mark_does_not_include_a_later_hand_over() {
		let g = gate();
		let m0 = g.mark(); // frame N-1's hand-over is not made yet: n = 0
		assert_eq!(m0.n, 0);
		g.set();
		assert_eq!((g.issued.load(Ordering::SeqCst), g.done.load(Ordering::SeqCst)), (1, 0));
		m0.wait(); // the hand-over above is still pending, and this returns
		g.clear();
		assert_eq!((g.issued.load(Ordering::SeqCst), g.done.load(Ordering::SeqCst)), (1, 1));
		assert!(!g.pending.load(Ordering::SeqCst));
	}

	/// A mark taken after a hand-over waits until that submit has returned (`clear`), and not longer.
	#[test]
	fn a_mark_waits_until_its_hand_over_is_submitted() {
		let g = gate();
		g.set();
		let m1 = g.mark();
		assert_eq!(m1.n, 1);
		let (returned, h) = waits_for(m1, 100);
		assert!(!returned.load(Ordering::SeqCst), "the mark returned before the submit");
		g.clear();
		h.join().unwrap();
		assert!(returned.load(Ordering::SeqCst));
		// The next hand-over is not in the old mark's way, a new mark of it is.
		g.set();
		let m2 = g.mark();
		assert_eq!(m2.n, 2);
		let (returned2, h2) = waits_for(m2, 100);
		assert!(!returned2.load(Ordering::SeqCst));
		g.clear();
		h2.join().unwrap();
	}

	/// When the present thread ends (also by a panic) `Release` counts every hand-over as done: no mark waits forever.
	#[test]
	fn release_frees_the_marks() {
		let g = gate();
		g.set();
		g.set(); // cannot happen with the real flush, but the counter logic must still end
		let m = g.mark();
		let (returned, h) = waits_for(m, 100);
		assert!(!returned.load(Ordering::SeqCst));
		drop(super::Release(Arc::new((std::sync::Mutex::new(true), std::sync::Condvar::new())), g.clone()));
		h.join().unwrap();
		assert!(returned.load(Ordering::SeqCst) && !g.pending.load(Ordering::SeqCst));
	}
}

/// True while a frame's command buffers are handed over but not yet submitted.
struct Gate {
	pending: AtomicBool,
	/// Hand-overs made (`set`) and hand-overs whose submit has returned (`clear`): `done == issued` exactly when `pending` is false.
	issued: AtomicU64,
	done: AtomicU64,
	// True only while the encoder pool owns an offscreen submit.
	lock: Mutex<bool>,
	cv: Condvar,
}

impl Gate {
	fn new() -> Gate {
		Gate { pending: AtomicBool::new(false), issued: AtomicU64::new(0), done: AtomicU64::new(0), lock: Mutex::new(false), cv: Condvar::new() }
	}

	fn wait(&self) {
		if !self.pending.load(Ordering::Acquire) {
			return;
		}
		let _t = super::profile::span("sgate");
		let _w = crate::runlog::waiting("the present thread's submit of the last frame (presenter gate)");
		let mut g = self.lock.lock().unwrap();
		while self.pending.load(Ordering::Acquire) {
			g = self.cv.wait(g).unwrap();
		}
	}

	fn set(&self) {
		self.issued.fetch_add(1, Ordering::AcqRel);
		self.pending.store(true, Ordering::Release);
	}

	fn clear(&self) {
		let _g = self.lock.lock().unwrap();
		self.done.store(self.issued.load(Ordering::Acquire), Ordering::Release);
		self.pending.store(false, Ordering::Release);
		self.cv.notify_all();
	}

	/// The gate now: every hand-over made so far (`GateMark`).
	fn mark(self: &Arc<Self>) -> GateMark {
		GateMark { gate: self.clone(), n: self.issued.load(Ordering::Acquire) }
	}

	/// Waits until the hand-over numbered `n` (`GateMark`) has been submitted (or the present thread is gone).
	fn wait_done(&self, n: u64) {
		if self.done.load(Ordering::Acquire) >= n {
			return;
		}
		let mut g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
		while self.done.load(Ordering::Acquire) < n {
			g = self.cv.wait(g).unwrap_or_else(|e| e.into_inner());
		}
	}
}

/// Clears the `busy` flag and the gate when the present thread ends, also by a panic (a submit or present error): the render
/// thread would otherwise wait for them forever in `flush` / `Gate::wait`. Its next hand-over then finds the channel closed and
/// submits and presents inline.
struct Release(Arc<(Mutex<bool>, Condvar)>, Arc<Gate>);

impl Drop for Release {
	fn drop(&mut self) {
		*self.0 .0.lock().unwrap_or_else(|e| e.into_inner()) = false;
		self.0 .1.notify_all();
		let prefix = self.1.lock.lock().unwrap_or_else(|e| e.into_inner());
        // A failed surface acquisition must not release the encoder worker.
        if *prefix { return; }
		self.1.done.store(self.1.issued.load(Ordering::Acquire), Ordering::Release);
		self.1.pending.store(false, Ordering::Release);
		self.1.cv.notify_all();
	}
}

/// [PC] The viewer's queue. Queue WRITES (`write_buffer`, `write_buffer_with`, `write_texture`) are deferred when the present thread takes
/// the frames (qdefer.rs): they are listed in call order and the present thread applies them right before it submits that frame, so the
/// render thread never waits for the previous frame's submit to write. Every other use goes through `sync`: wait until the deferred submit of
/// the previous frame has returned, apply whatever is pending in order, then use the wgpu queue.
pub struct GatedQueue {
	q: wgpu::Queue,
	gate: Arc<Gate>,
	/// Some: writes are deferred (see the module doc of qdefer.rs); None: they go to the queue at once (after the gate).
	pending: Option<Arc<PendingWrites>>,
	stage: bool,
}

impl GatedQueue {
	/// A queue with no gate and no deferral: its writes and submits go straight to `q` (the scene build on its background thread).
	pub(super) fn immediate(q: wgpu::Queue) -> GatedQueue {
		GatedQueue { q, gate: Arc::new(Gate::new()), pending: None, stage: false }
	}

	// Keep the same submit gate. Flush older writes once before issuing
	// the short run that would otherwise be staged and drained immediately.
	#[cfg(feature="scene-winner")]
	pub(super) fn direct_batch(&self) -> Self {
		Self { q: self.sync().clone(), gate: self.gate.clone(), pending: None, stage: false }
	}

	/// Only the drawing thread hands frames over. Leave older writes for the next required sync.
	#[cfg(feature = "scene-winner")]
	pub(super) fn try_direct_batch(&self) -> Option<Self> {
		let pending = self.deferring()?;
		if self.gate.pending.load(Ordering::Acquire) {
			return None;
		}
		if !batch::enabled() || crate::devtune::f32("submit_stage", 1.) <= 0.5 {
			return Some(self.direct_batch());
		}
		let stage = pending.has_backlog()?;
		if !stage { pending.raw_access(); }
		Some(Self {
			q: self.q.clone(), gate: self.gate.clone(),
			pending: stage.then(|| pending.clone()), stage,
		})
	}

	#[cfg(feature = "scene-winner")]
	pub(super) fn stages_batch(&self) -> bool {
		self.stage
	}

	/// The wgpu queue, for a submit, a read-back or any use that must come after every earlier write: waits for the previous frame's
	/// deferred submit (as the old `Deref` did), then applies the pending writes in order.
	#[track_caller]
	pub(super) fn sync(&self) -> &wgpu::Queue {
		self.gate.wait();
		if let Some(p) = &self.pending {
			p.raw_access();
			let site = std::panic::Location::caller();
			let detail = trace::enabled().then(|| site.to_string());
			let _sync = detail.as_deref().and_then(|s| trace::event("q_sync", s, 1));
			p.flush_to(&self.q, "sync");
		}
		&self.q
	}

	/// The pending list when a write may be listed: not inside a build error scope (pipe_guard.rs). A write made inside a scope must reach
	/// wgpu inside it, or an error it causes (an invalid texture) escapes the scope and wgpu's default handler panics. Those are one-time
	/// init paths, so the `sync` they pay for (gate wait + flush) costs nothing per frame.
	fn deferring(&self) -> Option<&Arc<PendingWrites>> {
		self.pending.as_ref().filter(|_| !super::pipe_guard::in_scope())
	}

	pub(super) fn defers_writes(&self) -> bool {
		self.deferring().is_some()
	}

	/// Admission for a bounded burst by the frame owner. This is not a
	/// reservation. Normal hand-over and skipped-frame settlement still
	/// account for every operation added to this same pending list.
	pub(super) fn room_for_writes(&self, bytes: usize) -> bool {
		!self.stage && self.deferring().is_some_and(|p| {
			p.listed_bytes().saturating_add(bytes) <= super::qdefer::LISTED_CAP
		})
	}

	/// True only after the entire range has been listed once.
	#[cfg(feature = "scene-winner")]
	pub(in crate::viewer) fn try_stage_tie(&self, dst: &wgpu::Buffer,
	    offset: u64, bytes: &[u8]) -> bool {
		let Some(pending) = self.deferring() else { return false };
		pending.stage_tie(dst, offset, bytes)
	}

	/// Drops the still-listed writes to `tex` (this frame's, not yet handed over) because a LATER write covers the whole texture and is made
	/// outside this list (the overlay helper, gpu/ovwrite.rs). No wait; scans nothing unless a texture write is listed.
	pub(super) fn cancel_texture_writes(&self, tex: &wgpu::Texture) {
		if let Some(p) = &self.pending {
			p.cancel_textures(|t| t == tex);
		}
	}

	/// Only an index copy between the two prop banks. A raw queue user
    /// drains this operation before seeing either bank.
    #[track_caller]
    pub(super) fn move_indices(&self, commands: wgpu::CommandBuffer) {
        #[cfg(feature = "scene-winner")]
        if crate::devtune::f32("ap_list", 0.) > 0.5
            && crate::devtune::f32("body_ready", 0.) < 0.5
            && let Some(p) = self.deferring()
        {
            p.move_indices(&self.q, commands);
            return;
        }
        self.sync().submit(Some(commands));
    }

    /// `Queue::write_buffer`: listed (no wait) when deferring, else made at once.
	#[track_caller]
	pub(super) fn write_buffer(&self, buffer: &wgpu::Buffer, offset: wgpu::BufferAddress, data: &[u8]) {
		match self.deferring() {
			Some(p) => {
				if self.stage && let Some(mut view) = Staged::new(p, &self.q, buffer, offset, data.len()) {
					view.slice(..).copy_from_slice(data);
					return;
				}
				p.write_buffer(buffer, offset, data);
			}
			None => self.sync().write_buffer(buffer, offset, data),
		}
	}

	/// Keep the submitted snapshot alive through the normal ordered drain.
	/// Immediate, staged, and error-scope writes keep their existing path.
	#[cfg(feature = "scene-winner")]
	#[track_caller]
	pub(super) fn write_shared<P: bytemuck::Pod + Send + Sync>(
		&self, buffer: &wgpu::Buffer, offset: u64, data: &Arc<Vec<P>>,
	) {
		let bytes = std::mem::size_of_val(data.as_slice()) as u64;
		if !self.stage && let Some(p) = self.deferring()
			&& offset.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
			&& bytes.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
			&& offset.checked_add(bytes).is_some_and(|end| end <= buffer.size())
		{
			p.write_shared(buffer, offset, data);
		} else {
			self.write_buffer(buffer, offset, bytemuck::cast_slice(data.as_slice()));
		}
	}

	/// `Queue::write_buffer_with`: the write is ordered where the returned view is dropped.
	#[track_caller]
	pub(super) fn write_buffer_with(&self, buffer: &wgpu::Buffer, offset: wgpu::BufferAddress, size: wgpu::BufferSize) -> Option<WriteView<'_>> {
		match self.deferring() {
			Some(p) => {
				let bytes = size.get() as usize;
				if self.stage && let Some(view) = Staged::new(p, &self.q, buffer, offset, bytes) {
					return Some(WriteView::Staged(view));
				}
				Some(WriteView::Deferred(DeferredView::new(p, buffer, offset, bytes)))
			}
			None => self.sync().write_buffer_with(buffer, offset, size).map(WriteView::Direct),
		}
	}

	/// `Queue::write_texture`: listed (no wait) when deferring, else made at once.
	#[track_caller]
	pub(super) fn write_texture(&self, texture: wgpu::TexelCopyTextureInfo<'_>, data: &[u8], layout: wgpu::TexelCopyBufferLayout, size: wgpu::Extent3d) {
        let _tex = crate::viewer::framecsv::events::event("texture", "write_texture", data.len());
		match self.deferring() {
			Some(p) => p.write_texture(texture.texture, TexMeta { mip_level: texture.mip_level, origin: texture.origin, aspect: texture.aspect, layout, size }, data),
			None => self.sync().write_texture(texture, data, layout, size),
		}
	}

	/// [b108 F2] `Queue::write_texture` of a whole buffer the caller is done with: listed without a copy (qdefer.rs `Op::OwnTex`) when
	/// deferring, else made at once; either way `back` gets the buffer when the bytes are spent.
	#[track_caller]
	pub(super) fn write_texture_owned(&self, texture: wgpu::TexelCopyTextureInfo<'_>, data: Vec<u8>, layout: wgpu::TexelCopyBufferLayout, size: wgpu::Extent3d, back: fn(Vec<u8>)) {
        let _tex = crate::viewer::framecsv::events::event("texture", "write_texture_owned", data.len());
		match self.deferring() {
			Some(p) => p.write_texture_owned(texture.texture, TexMeta { mip_level: texture.mip_level, origin: texture.origin, aspect: texture.aspect, layout, size }, data, back),
			None => {
				self.sync().write_texture(texture, &data, layout, size);
				back(data);
			}
		}
	}

	/// `Queue::get_timestamp_period` (a constant of the device: no wait, no flush).
	pub(super) fn get_timestamp_period(&self) -> f32 {
		self.q.get_timestamp_period()
	}

	/// The gate now (see `GateMark`), for a helper that uses `raw` instead of this queue.
	pub(super) fn mark(&self) -> GateMark {
		self.gate.mark()
	}

	/// The queue without the gate wait and without the pending writes: only after `GateMark::wait` of a mark taken on the render thread,
	/// and only for work that does not depend on this frame's queue writes (the overlay copy, gpu/ovwrite.rs).
	pub(super) fn raw(&self) -> wgpu::Queue {
		if let Some(p) = &self.pending { p.raw_access(); }
		self.q.clone()
	}
}

impl crate::fmv::present::QueueWrites for GatedQueue {
	fn write_buffer(&self, buffer: &wgpu::Buffer, offset: u64, data: &[u8]) {
		GatedQueue::write_buffer(self, buffer, offset, data);
	}

	fn write_texture(&self, texture: wgpu::TexelCopyTextureInfo<'_>, data: &[u8], layout: wgpu::TexelCopyBufferLayout, size: wgpu::Extent3d) {
		GatedQueue::write_texture(self, texture, data, layout, size);
	}
}

/// [PC] What `GatedQueue::write_buffer_with` hands out: wgpu's own staging view, or the deferred one (qdefer.rs).
pub(super) enum WriteView<'a> {
	Direct(wgpu::QueueWriteBufferView),
	Staged(Staged<'a>),
	Deferred(DeferredView<'a, wgpu::Buffer, wgpu::Texture>),
}

impl WriteView<'_> {
	pub(super) fn slice<S: std::ops::RangeBounds<usize>>(&mut self, bounds: S) -> wgpu::WriteOnly<'_, [u8]> {
		match self {
			WriteView::Direct(v) => v.slice(bounds),
			WriteView::Staged(v) => v.slice(bounds),
			WriteView::Deferred(v) => v.slice(bounds),
		}
	}
}

/// [PC] The gate's state at one moment: every deferred submit handed over before it. `wait` returns once those have all returned
/// from `Queue::submit`, without waiting for a LATER hand-over (a helper thread must not wait on the frame that is being built).
pub(super) struct GateMark {
	gate: Arc<Gate>,
	n: u64,
}

impl GateMark {
	pub(super) fn wait(&self) {
		self.gate.wait_done(self.n);
	}
}

enum Task {
    #[cfg(windows)]
    Native(Box<dyn FnOnce()+Send>),
    Present(Job),
    Acquire(Arc<wgpu::Surface<'static>>,mpsc::Sender<wgpu::CurrentSurfaceTexture>),
}
impl Presenter {
    #[cfg(windows)]
    pub(in crate::viewer) fn acquire_native(&self, job: Box<dyn FnOnce()+Send>) {
        let Some((worker,_)) = &self.worker else { return job(); };
        if let Err(mpsc::SendError(Task::Native(job))) = worker.send(Task::Native(job)) {
            job();
        }
    }

    pub(in crate::viewer) fn after_scene(&self)->bool {
        self.worker.is_some() && self.defer && cfg!(windows)
            && crate::devtune::f32("window_after",0.)>0.5
            && std::env::var_os("RAC_GPU_PASSES").is_none()
            && std::env::var_os("RAC_E28_TAP").is_none()
    }

    // The existing worker serialises this behind the prior present. Only
    // the render owner consumes the result or reconfigures the surface.
    pub(in crate::viewer) fn early_image(&self,s:&Arc<wgpu::Surface<'static>>)
        ->Option<mpsc::Receiver<wgpu::CurrentSurfaceTexture>> {
        let (worker,_)=self.worker.as_ref()?;
        let (tx,rx)=mpsc::channel();
        worker.send(Task::Acquire(s.clone(),tx)).ok()?;
        Some(rx)
    }
	/// `vendor`: the adapter's PCI vendor id (the thread's default, see the module doc).
	pub(super) fn new(queue: wgpu::Queue, vendor: u32) -> Presenter {
		let gate = Arc::new(Gate::new());
		let defer = std::env::var("RAC_SUBMIT_DEFER").map_or(true, |v| v != "0");
		let busy = Arc::new((Mutex::new(false), Condvar::new()));
		let pending = Arc::new(PendingWrites::default());
		let on = std::env::var("RAC_PRESENT_THREAD").map_or(vendor == 0x10de, |v| v != "0");
		eprintln!("present: {}", if on { "on the present thread" } else { "inline (render thread)" });
		let log = std::env::var("RAC_PRESENT_LOG").is_ok_and(|v| v == "1");
        let worker = on.then(|| -> Option<_> {
			let (tx, rx) = mpsc::channel::<Task>();
			let (q, b, g, pw) = (queue.clone(), busy.clone(), gate.clone(), pending.clone());
			let h = std::thread::Builder::new()
				.name("present".into())
				.spawn(move || {
					let _release = Release(b.clone(), g.clone());
					let (mut n, mut ns) = (0u64, 0u64);
					let mut sub = (0u64, 0u64);
					crate::hot::thread();
                    while let Ok(task) = rx.recv() {
                        let job=match task {
                            Task::Present(job)=>job,
                            #[cfg(windows)]
                            Task::Native(job)=>{
                                let t=Instant::now();
                                job();
                                super::framecsv::present_step('I',t,t.elapsed().as_secs_f32()*1000.);
                                continue;
                            }
                            Task::Acquire(surface,result)=>{
                                let t=Instant::now();
                                let image={
                                    let _wait = crate::viewer::framecsv::events::event("acquire", "surface", 1);
                                    surface.get_current_texture()
                                };
                                super::framecsv::present_step('I',t,t.elapsed().as_secs_f32()*1000.);
                                drop(surface);
                                let _=result.send(image);
                                continue;
                            }
                        };
						let Job { parts, last, submit, frame, mid, ov, writes, body } = job;
						let hold = frame.holds_gate(); // [PC] fgen: our own Vulkan present is a raw queue call: the gate stays shut until it returned
						if submit {
							// The frame's queue writes first, in call order (qdefer.rs): the enc-finish jobs run meanwhile.
							if let Some(w) = writes {
								apply_writes(&pw, &q, w);
							}
							let t0 = Instant::now();
							let mut cmds: Vec<wgpu::CommandBuffer> = parts.into_iter().filter_map(|rx| rx.recv().ok()).collect();
							cmds.extend(last);
							let t1 = t0.elapsed().as_nanos() as u64;
							super::framecsv::present_step('U', t0, t1 as f32 / 1e6);
							let ts = Instant::now();
                            // The gate protects the previous frame's inputs through
                            // its last draw. Only the presenter can acquire and copy
                            // this image. busy protects the target up to present.
                            let copy = !hold && frame.separate_copy();
							{
                                let _submit = crate::viewer::framecsv::events::event("submit", "command_buffers", cmds.len());
                                submit_parts(&q, cmds, mid, ov, (!copy).then_some(&frame), body, true);
                            }
                            if copy {
                                g.clear();
                                frame.complete_copy(&q);
                            }
							super::framecsv::present_step('V', ts, ts.elapsed().as_secs_f32() * 1000.0);
							sub = (sub.0 + t1, sub.1 + t0.elapsed().as_nanos() as u64 - t1);
							if !hold && !copy {
								g.clear();
							}
						}
						let frame = frame.submitted();
						let t = Instant::now();
						let ok = frame.map(|f| f.present(&q));
						if hold {
							g.clear();
						}
						let d = t.elapsed().as_nanos() as u64;
						if ok.is_some_and(counted) { super::framecsv::present(t, d as f32 / 1e6); }
						(n, ns) = (n + 1, ns + d);
						if log && n == 300 {
							eprintln!("present-thread: {:.2} ms inside present, {:.2} ms waiting for the parts, {:.2} ms in submit (avg of {n})", ns as f64 / n as f64 / 1e6, sub.0 as f64 / n as f64 / 1e6, sub.1 as f64 / n as f64 / 1e6);
							(n, ns, sub) = (0, 0, (0, 0));
						}
						*b.0.lock().unwrap() = false;
						b.1.notify_all();
					}
				})
                .map_err(|err| eprintln!("present: no worker ({err}), presenting inline")).ok()?;
            Some((tx, h))
        }).flatten();
		let defer_writes = worker.is_some() && defer && cuts_mode() == 2 && std::env::var("RAC_WRITE_DEFER").map_or(true, |v| v != "0");
		eprintln!("present: queue writes {}", if defer_writes { "deferred to the present thread" } else { "made on the render thread" });
		Presenter { queue, worker, busy, gate, defer, pending, defer_writes }
	}

	/// The viewer's queue, gated on the deferred submit (see the module doc).
	pub(super) fn gated(&self) -> GatedQueue {
		GatedQueue { q: self.queue.clone(), gate: self.gate.clone(), pending: self.defer_writes.then(|| self.pending.clone()), stage: false }
	}

	/// [PC] ntex: the writes listed for a frame that will not be handed over (`skipped`: the window image was not acquired, a draw step
	/// returned early) or that grew past `qdefer::LISTED_CAP`: applied now, in call order, after the previous frame's submit (as
	/// `GatedQueue::sync` does). Only one small buffer list can share the next submit. Without a staging limit a
	/// run of skipped frames (a lost device) kept listing every write and the arena doubled until a 34 GB allocation aborted the process.
	pub(super) fn settle_listed(&self, skipped: bool) {
		upload_limit::draw(&self.queue, skipped);
		let listed = self.pending.listed_bytes();
		if !super::qdefer::must_settle(listed, skipped) {
			return;
		}
		static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
		if !skipped && !LOGGED.swap(true, Ordering::Relaxed) {
			eprintln!("present: {:.0} MB of queue writes listed without a hand-over: applied at once (logged once)", listed as f64 / 1048576.0);
		}
		self.flush();
		self.gate.wait();
		if let Some(mut list) = self.pending.take() {
			let share = skipped && self.pending.share_submit(&list);
			list.apply_to(&self.queue, "settle");
			self.pending.recycle(list);
			if share { return; }
		}
		let _submit = trace::event("q_submit", "settle", 0);
		self.queue.submit(std::iter::empty());
		self.pending.submitting();
	}

	/// Waits until no present is in flight.
	pub(super) fn flush(&self) {
        self.flush_surface();
        self.gate.wait();
    }

    /// Just the preceding present. The current offscreen prefix has its
    /// own join directly after the matching surface acquisition.
    pub(super) fn flush_surface(&self) {
		let mut g = self.busy.0.lock().unwrap();
		let _w = (*g).then(|| crate::runlog::waiting("the present thread's last present (presenter flush)"));
		while *g {
			g = self.busy.1.wait(g).unwrap();
		}
	}

	/// Presents `frame` (inline, or on the worker once the previous present has returned).
	pub(super) fn present(&self, frame: FrameImage) {
		self.pending.submitting();
		let Some((tx, _)) = &self.worker else {
			present_timed(&self.queue, frame);
			return;
		};
		{
			let _t = super::profile::span("pflush");
			self.flush();
		}
		*self.busy.0.lock().unwrap() = true;
		if frame.holds_gate() {
			self.gate.set(); // [PC] fgen: no render-thread submit during our own Vulkan present (the worker clears it after the present)
		}
		if let Err(mpsc::SendError(Task::Present(job))) = tx.send(Task::Present(Job { parts: Vec::new(), last: None, submit: false, frame, mid: None, ov: 0, writes: None, body: Default::default() })) {
			*self.busy.0.lock().unwrap() = false;
			present_timed(&self.queue, job.frame);
			self.gate.clear();
		}
	}

	/// Submits the frame's command buffers (`cuts` parts in order, then `last`) and presents `frame`. With the worker and
	/// RAC_SUBMIT_DEFER on this returns at once: the present thread collects the parts, submits and presents; any use of the
	/// viewer's `GatedQueue` meanwhile waits for the submit. Otherwise submit here and present as `present`.
	pub(super) fn present_frame(&self, cuts: Cuts, last: wgpu::CommandBuffer, frame: FrameImage) {
		let Some((tx, _)) = self.worker.as_ref().filter(|_| self.defer && cuts.mode == 2) else {
			self.pending.flush_to(&self.queue, "inline");
			cuts.submit_frame(&self.queue, last, Some(&frame));
			self.present(frame);
			return;
		};
		{
			let _t = super::profile::span("pflush");
			self.flush();
		}
		*self.busy.0.lock().unwrap() = true;
		self.gate.set();
		let body = upload_limit::take(&self.queue, cuts.parts.len() + 1);
		let job = Job { body, parts: cuts.parts, last: Some(last), submit: true, frame, mid: cuts.mid, ov: super::gpu::ovwrite::issued(), writes: self.pending.take_frame() };
		if let Err(mpsc::SendError(Task::Present(Job { parts, last, frame, mid, ov, writes, body, .. }))) = tx.send(Task::Present(job)) {
			if let Some(w) = writes {
				apply_writes(&self.pending, &self.queue, w);
			}
			let mut cmds: Vec<wgpu::CommandBuffer> = parts.into_iter().filter_map(|rx| rx.recv().ok()).collect();
			cmds.extend(last);
			submit_parts(&self.queue, cmds, mid, ov, Some(&frame), body, false);
			self.gate.clear();
			*self.busy.0.lock().unwrap() = false;
			present_timed(&self.queue, frame);
		}
	}
}

impl Presenter {
	/// True when `present_frame_enc` can hand the final encoder to the present thread (worker on, deferred submit, parallel finish).
	pub(super) fn defers_finish(&self, cuts: &Cuts) -> bool {
		self.worker.is_some() && self.defer && cuts.mode == 2
	}

	/// Like `present_frame`, but the frame's final encoder is finished on an enc-finish thread too (it was the one `finish` left on
	/// the render thread, ~1.1 ms a frame): same command buffers in the same order, so the GPU work and the picture are unchanged.
	/// Only when `defers_finish`; the caller finishes `enc` itself otherwise.
	pub(super) fn present_frame_enc(&self, mut cuts: Cuts, enc: wgpu::CommandEncoder, frame: FrameImage) {
		let Some((tx, _)) = self.worker.as_ref() else { unreachable!("checked by defers_finish") };
		let (ctx, crx) = mpsc::channel();
		finish_job(move || {
			let _ = ctx.send(enc.finish());
		});
		cuts.parts.push(crx);
		{
			let _t = super::profile::span("pflush");
			self.flush();
		}
		*self.busy.0.lock().unwrap() = true;
		self.gate.set();
		let body = upload_limit::take(&self.queue, cuts.parts.len());
		let job = Job { body, parts: cuts.parts, last: None, submit: true, frame, mid: cuts.mid, ov: super::gpu::ovwrite::issued(), writes: self.pending.take_frame() };
		if let Err(mpsc::SendError(Task::Present(Job { parts, last, frame, mid, ov, writes, body, .. }))) = tx.send(Task::Present(job)) {
			if let Some(w) = writes {
				apply_writes(&self.pending, &self.queue, w);
			}
			let cmds: Vec<wgpu::CommandBuffer> = parts.into_iter().filter_map(|rx| rx.recv().ok()).chain(last).collect();
			submit_parts(&self.queue, cmds, mid, ov, Some(&frame), body, false);
			self.gate.clear();
			*self.busy.0.lock().unwrap() = false;
			present_timed(&self.queue, frame);
		}
	}
}

impl Drop for Presenter {
    fn drop(&mut self) {
        let prefix = *self.gate.lock.lock().unwrap_or_else(|e| e.into_inner());
        if prefix { self.gate.wait(); }
		if let Some((tx, h)) = self.worker.take() {
			drop(tx);
			let _ = h.join();
		}
		upload_limit::close(&self.queue);
	}
}

/// [PC] Splits a frame's command encoding into several encoders at pass boundaries so that `CommandEncoder::finish` (wgpu
/// records and validates the whole frame there: ~4 ms of CPU at max settings) can run on other threads while the render
/// thread keeps encoding. The command buffers are submitted together, in order, in the one `submit` the frame had before, so
/// the GPU work, the `write_buffer` order and the picture are unchanged.
/// RAC_ENC_SPLIT=0 one encoder (old), 1 split with serial finish (timing: spans `f_*`), 2 split with parallel finish (default).
pub(super) struct Cuts {
    sun_at: Option<usize>,
	mode: u8,
	group: u8,
	parts: Vec<mpsc::Receiver<wgpu::CommandBuffer>>,
	/// [PC] ReShade add-on: (parts before the split, hook), set by `split`.
	mid: Option<(usize, Hook)>,
}

impl Cuts {
	pub(super) fn new() -> Cuts {
		static MODE: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
		// Fewer than 3 hardware threads: nothing to run the finishes on, keep the single encoder.
		let few = std::thread::available_parallelism().map_or(false, |n| n.get() < 3);
		let mode = *MODE.get_or_init(|| std::env::var("RAC_ENC_SPLIT").ok().and_then(|v| v.parse().ok()).unwrap_or(if few { 0 } else { 2 }));
		Cuts { sun_at: None, mode, group: cuts::group(mode), parts: Vec::new(), mid: None }
	}

	/// [PC] ReShade add-on: ends the current encoder like `cut` (also in mode 0, finishing it here when not in mode 2) and
	/// makes the submit of the frame two: everything up to here, then `hook`, then the rest.
	pub(super) fn split(&mut self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, hook: Hook) {
		// One hook per frame: a second split would silently replace the first (its DX12 job would never run; review R16 F6). Callers
		// test `has_hook` first; the upscaler slot runs one upscaler per frame.
		debug_assert!(self.mid.is_none(), "Cuts::split: the frame's submit hook is taken already");
		let old = std::mem::replace(enc, device.create_command_encoder(&Default::default()));
		let (tx, rx) = mpsc::channel();
		if self.mode == 2 {
			finish_job(move || {
				let _ = tx.send(old.finish());
			});
		} else {
			let _ = tx.send(old.finish());
		}
		self.parts.push(rx);
		self.mid = Some((self.parts.len(), hook));
	}

	/// Whether `split` already set the frame's one hook.
	pub(super) fn has_hook(&self) -> bool {
		self.mid.is_some()
	}

	/// [PC] Upscaler (upscale/ffx_frame.rs, Vulkan): ends the current encoder like `split` (in every mode) and puts `raw`, a
	/// finished command buffer recorded only through `as_hal_mut` (wgpu 30 forbids mixing that with wgpu commands in one
	/// encoder), after it; `enc` continues fresh. Same submit, same order.
	pub(super) fn raw(&mut self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, raw: wgpu::CommandBuffer) {
		// [PC] RAC_GPU_PASSES row `upscaler raw` (DLSS / FSR evaluate): start stamp before, end stamp after the raw buffer.
		let pt = super::passtime::open(enc, "upscaler raw");
		let old = std::mem::replace(enc, device.create_command_encoder(&Default::default()));
		super::passtime::close(enc, pt);
		let (tx, rx) = mpsc::channel();
		if self.mode == 2 {
			finish_job(move || {
				let _ = tx.send(old.finish());
			});
		} else {
			let _ = tx.send(old.finish());
		}
		self.parts.push(rx);
		let (tx, rx) = mpsc::channel();
		let _ = tx.send(raw);
		self.parts.push(rx);
	}

	/// Submits the frame's command buffers (`take`), in two halves with the hook between them when `split` was used.
	pub(super) fn submit(self, q: &wgpu::Queue, last: wgpu::CommandBuffer) {
		self.submit_frame(q, last, None);
	}

	/// `submit`, the last submit through the frame's window image (fgen/present.rs `submit_last`).
	pub(super) fn submit_frame(mut self, q: &wgpu::Queue, last: wgpu::CommandBuffer, frame: Option<&FrameImage>) {
		let mid = self.mid.take();
		let body = frame.map(|_| upload_limit::take(q, self.parts.len() + 1)).unwrap_or_default();
		submit_parts(q, self.take(last), mid, super::gpu::ovwrite::issued(), frame, body, false);
	}

	/// Ends the current encoder (no open pass allowed) and continues with a fresh one in `enc`.
	pub(super) fn cut(&mut self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, name: &'static str) {
		if self.mode == 0 || cuts::joined(self.group, name) {
			return;
		}
		let old = std::mem::replace(enc, device.create_command_encoder(&Default::default()));
		let (tx, rx) = mpsc::channel();
		if self.mode == 1 {
			let _t = super::profile::span(name);
			let _ = tx.send(old.finish());
		} else {
			finish_job(move || {
				let _ = tx.send(old.finish());
			});
		}
		self.parts.push(rx);
	}

	/// All command buffers of the frame in order, `last` being the final encoder's.
	pub(super) fn take(mut self, last: wgpu::CommandBuffer) -> Vec<wgpu::CommandBuffer> {
		let _t = super::profile::span("fjoin");
		let _w = crate::runlog::waiting("the frame's parallel command encoders");
		let mut v: Vec<wgpu::CommandBuffer> = self.parts.drain(..).filter_map(|rx| rx.recv().ok()).collect();
		v.push(last);
		v
	}
}

/// Two threads of their own (not rayon's global pool: the game thread's parallel loops must not delay a frame's finish, nor the other way round).
/// [PC] A panicking job drops its sender: `take` and the
/// present worker skip that command buffer. Aborts as before in strict runs.
fn finish_job(job: impl FnOnce() + Send + 'static) {
    let queued = crate::viewer::framecsv::events::enabled().then(Instant::now);
    let job = move || {
        let _job = queued.and_then(|t| crate::viewer::framecsv::events::event("finish", "queue_us", t.elapsed().as_micros() as usize));
        job();
    };
    static POOL: std::sync::OnceLock<Option<rayon::ThreadPool>> = std::sync::OnceLock::new();
    let pool=POOL.get_or_init(|| {
		let handler = |_| match super::gpu_errors::strict() {
			true => std::process::abort(),
			// Counted like a wgpu error, so a panic in every frame ends in the escalation, not a silent freeze.
			false => super::gpu_errors::note("command encoder panic", "a frame's command encoder panicked while finishing (that part of the frame is dropped)"),
		};
		rayon::ThreadPoolBuilder::new().num_threads(2)
            // Submit blocks on these workers. Match the presenter's scheduling class.
            .start_handler(|_| crate::hot::thread())
            .thread_name(|i| format!("enc-finish-{i}")).panic_handler(handler).build()
            .map_err(|err|eprintln!("present: no encoder workers ({err}), finishing inline")).ok()
    });
    if let Some(pool)=pool {pool.spawn(job);} else {job();}
}
