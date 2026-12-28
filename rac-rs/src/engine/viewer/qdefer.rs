//! [PC] Deferred queue writes: the render thread's `write_buffer` / `write_texture` / `write_buffer_with` calls
//! no longer wait for the present thread's submit of the previous frame.
//!
//! Why the gate existed (presenter.rs): wgpu applies a queue write at the NEXT `Queue::submit`, so a write of frame N+1 made before
//! frame N's submit would show in frame N. Every use of the queue therefore waited until the present thread had submitted frame N
//! (`Gate::wait`), which put the present thread's latency (waiting for the enc-finish jobs, a `finish()` of 4 ms in 2 % of the frames)
//! straight into the render thread's frame (span `sgate`).
//!
//! The order is the only thing that matters, so the writes are kept in a list instead: `Pending` collects (target, offset, bytes) in
//! call order, the hand-over of frame N (`Presenter::present_frame*`) takes the list and gives it to the present thread, and the present
//! thread applies it in order right before it submits frame N's command buffers. A write
//! made after the hand-over goes into the next list, so it lands after frame N's submit exactly as the gate guaranteed. The
//! direct batches may fill staging views after the previous submit. Their drops stay in list order.
//!
//! Anything that needs the queue itself (a `submit`, a read-back, a write it must have seen) calls `GatedQueue::sync`: wait for the
//! gate as before, then apply whatever is pending in order, then use the queue. A write is therefore never behind an operation
//! that was issued after it. The bytes are copied at the call or pinned by an immutable Arc until the sink copies them.
//!
//! The list is generic over the target types so the ordering can be unit-tested without a GPU (`Sink`).
//!
//! Three limits keep this exact and small (v0.4.3 review): a write made inside a build error scope is NOT listed (`pipe_guard::in_scope`,
//! `GatedQueue::deferring`: it reaches wgpu inside the scope); a listed texture write that a later whole-texture write from outside
//! the list replaces is dropped (`cancel_textures`, used by the overlay helper); and a byte arena that grew for one big frame is trimmed
//! when its frames are small again (`trim`), so the peak is not kept three to six times (current list, in flight, spares).
//!
//! [b108 F2] A whole picture the caller is done with (the sharp HUD, 14.7 MB at 1440p) is MOVED into the list (`write_texture_owned`,
//! `Op::OwnTex`) instead of copied into the arena: the same bytes reach the same texture at the same place in the order, and the buffer
//! goes back to its owner's pool (`back`) once applied or cancelled, so a picture allocates nothing here.

use std::ops::RangeBounds;
use std::panic::Location;
use std::sync::Mutex;

pub(super) mod batch;
mod reuse;
mod settle;
pub(super) mod staging;
pub(super) mod trace;

/// Where a texture write goes inside its texture and how the bytes are laid out (the plain-data part of `write_texture`'s arguments).
#[derive(Clone, Copy)]
pub(super) struct TexMeta {
	pub mip_level: u32,
	pub origin: wgpu::Origin3d,
	pub aspect: wgpu::TextureAspect,
	pub layout: wgpu::TexelCopyBufferLayout,
	pub size: wgpu::Extent3d,
}

// Keep the typed allocation and its destructor. Only the sink needs a byte
// slice. Pod excludes interior mutation, and the owner edits via copy-on-write.
#[cfg(feature = "scene-winner")]
trait SharedBytes: Send + Sync {
	fn bytes(&self) -> &[u8];
}

#[cfg(feature = "scene-winner")]
impl<P: bytemuck::Pod + Send + Sync> SharedBytes for Vec<P> {
	fn bytes(&self) -> &[u8] { bytemuck::cast_slice(self.as_slice()) }
}

#[cfg(feature = "scene-winner")]
mod index;

enum Op<B, T> {
    #[cfg(feature = "scene-winner")]
    MoveIndices { job: Box<index::Move>, site: trace::Site },
	#[cfg(feature = "scene-winner")]
	Shared { buf: B, offset: u64, data: std::sync::Arc<dyn SharedBytes>, site: trace::Site },
	Buf { buf: B, offset: u64, at: usize, len: usize, site: trace::Site },
	Tex { tex: T, meta: TexMeta, at: usize, len: usize, site: trace::Site },
	/// [b106 FPS2, review b104 RV1b-F2] A big deferred view's bytes, moved into the list instead of copied into the arena (`OWN_MIN`).
	Own { buf: B, offset: u64, data: Vec<u8>, site: trace::Site },
	/// [b108 F2] A texture write whose bytes were moved in (`Pending::write_texture_owned`); `back` takes the buffer once it is spent.
	OwnTex { tex: T, meta: TexMeta, data: Vec<u8>, back: fn(Vec<u8>), site: trace::Site },
	Staged { view: wgpu::QueueWriteBufferView, offset: u64, site: trace::Site },
}

/// A deferred view of at least this many bytes hands its buffer to the list (no second copy into the arena); a smaller one is
/// copied (a small copy costs less than keeping one more buffer per view in flight).
const OWN_MIN: usize = 64 << 10;

/// What the writes are applied to: the wgpu queue (or a recorder in the tests).
pub(super) trait Sink<B, T> {
	fn buffer_size(&self, _: &B) -> u64 { u64::MAX }
	fn buffer(&self, buf: &B, offset: u64, data: &[u8]);
	fn texture(&self, tex: &T, meta: &TexMeta, data: &[u8]);
}

impl Sink<wgpu::Buffer, wgpu::Texture> for wgpu::Queue {
	fn buffer_size(&self, buf: &wgpu::Buffer) -> u64 { buf.size() }

	fn buffer(&self, buf: &wgpu::Buffer, offset: u64, data: &[u8]) {
		self.write_buffer(buf, offset, data);
	}

	fn texture(&self, tex: &wgpu::Texture, m: &TexMeta, data: &[u8]) {
		self.write_texture(wgpu::TexelCopyTextureInfo { texture: tex, mip_level: m.mip_level, origin: m.origin, aspect: m.aspect }, data, m.layout, m.size);
	}
}

/// Arenas with more capacity than this are trimmed once their frames are small again (see `trim`).
const TRIM_ABOVE: usize = 8 << 20;
mod hysteresis;
#[cfg(any(feature = "scene-winner", test))]
mod parallel;
#[cfg(any(feature = "scene-winner", test))]
pub(super) const TIE_STAGE_MIN: usize = 512 << 10;

/// An arena that grew for one big frame (the props index rewrite at a layout change, a first-use texture, the 1.1 MB overlay fallback)
/// keeps that capacity for as long as its list is recycled: with the current list, the one in flight and the spares that is three to
/// six copies of the peak. Gives the memory back when the capacity is above 8 MB and more than 4 times what the list carried last
/// (`used`). The new capacity is twice `used` (at least 1 MB), so the test fails afterwards and a steady stream of frames never
/// reallocates.
fn trim(v: &mut Vec<u8>, used: usize) {
	if v.capacity() > TRIM_ABOVE && v.capacity() > used.saturating_mul(4) {
		v.shrink_to(used.saturating_mul(2).max(1 << 20));
	}
}

/// [PC] ntex: listed writes past this many bytes are applied at once (`Presenter::settle_listed`) instead of waiting for a hand-over.
/// A normal frame lists far less (the texture-pack swap-in stops at about 16 MB a frame); only frames that are not presented (a failed
/// window-image acquire, a draw step that returned early, a lost device) keep adding to the same list.
pub(super) const LISTED_CAP: usize = 256 << 20;

/// Whether the listed writes (`listed` bytes) are applied now: always when the frame they were made for is skipped (nothing will hand
/// them over), else only past `LISTED_CAP`. Two runs of the Gemlik HD pack aborted with "memory allocation of 34070724608 bytes failed"
/// (and 54728589312): after a lost device every frame was skipped, the list was never taken and its arena kept doubling.
pub(super) fn must_settle(listed: usize, skipped: bool) -> bool {
	listed > 0 && (skipped || listed > LISTED_CAP)
}

/// The writes of one frame, in call order, with their bytes in one arena.
pub(super) struct WriteList<B, T> {
	data: Vec<u8>,
	ops: Vec<Op<B, T>>,
	/// Bytes of the last frame this list carried (set by `apply`), for `trim`.
	last_fill: usize,
    small_uses: u8,
	/// How many of `ops` are texture writes (`cancel_textures` scans nothing when there is none).
	tex_ops: usize,
	/// Bytes outside the arena, including mapped staging views.
	own_bytes: usize,
	/// The `Op::Own` buffers after `apply`, for `Pending::recycle` to reuse.
	spent: Vec<Vec<u8>>,
	/// [b108 F2] The `Op::OwnTex` buffers after `apply` or `cancel_textures`, each with its owner's give-back (`Pending::recycle`).
	spent_tex: Vec<(Vec<u8>, fn(Vec<u8>))>,
}

impl<B, T> Default for WriteList<B, T> {
	fn default() -> Self {
		WriteList { data: Vec::new(), ops: Vec::new(), last_fill: 0, small_uses: 0, tex_ops: 0, own_bytes: 0, spent: Vec::new(), spent_tex: Vec::new() }
	}
}

impl<B, T> WriteList<B, T> {
	pub(super) fn is_empty(&self) -> bool {
		self.ops.is_empty()
	}

	#[cfg(test)]
	pub(super) fn len(&self) -> usize {
		self.ops.len()
	}

	#[track_caller]
	fn push_buffer(&mut self, buf: B, offset: u64, bytes: &[u8]) {
		self.push_buffer_at(buf, offset, bytes, Location::caller());
	}

	fn push_buffer_at(&mut self, buf: B, offset: u64, bytes: &[u8], site: trace::Site) {
		let at = self.data.len();
		{
            let _grow = (bytes.len() > self.data.capacity() - at)
                .then(|| crate::viewer::framecsv::events::event("arena_grow", "requested_bytes", at + bytes.len()));
            self.data.extend_from_slice(bytes);
        }
		self.ops.push(Op::Buf { buf, offset, at, len: bytes.len(), site });
	}

	fn push_owned(&mut self, buf: B, offset: u64, data: Vec<u8>, site: trace::Site) {
		self.own_bytes += data.len();
		self.ops.push(Op::Own { buf, offset, data, site });
	}

	#[track_caller]
	fn push_texture(&mut self, tex: T, meta: TexMeta, bytes: &[u8]) {
		let at = self.data.len();
		{
            let _grow = (bytes.len() > self.data.capacity() - at)
                .then(|| crate::viewer::framecsv::events::event("arena_grow", "requested_bytes", at + bytes.len()));
            self.data.extend_from_slice(bytes);
        }
		self.ops.push(Op::Tex { tex, meta, at, len: bytes.len(), site: Location::caller() });
		self.tex_ops += 1;
	}

	/// [b108 F2] A texture write whose bytes are moved in (no copy into the arena).
	#[track_caller]
	fn push_texture_owned(&mut self, tex: T, meta: TexMeta, data: Vec<u8>, back: fn(Vec<u8>)) {
		self.own_bytes += data.len();
		self.ops.push(Op::OwnTex { tex, meta, data, back, site: Location::caller() });
		self.tex_ops += 1;
	}

	/// Removes the texture writes `hit` selects and returns how many. Only for a texture that a later write replaces as a whole.
	/// [b108 F2] The moved-in buffer of a removed write is kept for its give-back (`spent_tex`).
	fn cancel_textures(&mut self, mut hit: impl FnMut(&T) -> bool) -> usize {
		if self.tex_ops == 0 {
			return 0;
		}
		let before = self.ops.len();
		// [b109 A-n1] In place (no new op array per call); a removed OwnTex hands its buffer to `spent_tex`, in the same order.
		let (own_bytes, spent_tex) = (&mut self.own_bytes, &mut self.spent_tex);
		self.ops.retain_mut(|op| {
			let gone = match &*op {
				Op::Tex { tex, .. } | Op::OwnTex { tex, .. } => hit(tex),
				_ => false,
			};
			if gone {
				if let Op::OwnTex { data, back, .. } = op {
					*own_bytes -= data.len();
					spent_tex.push((std::mem::take(data), *back));
				}
			}
			!gone
		});
		let gone = before - self.ops.len();
		self.tex_ops -= gone;
		if self.ops.is_empty() {
			self.data.clear(); // nothing refers to the arena any more
		}
		gone
	}

	/// Gives a peak arena back (see `trim`); the list is empty.
	fn trim(&mut self) {
        if hysteresis::defer(self.data.capacity(), self.last_fill, &mut self.small_uses) { return; }
		trim(&mut self.data, self.last_fill);
	}

	#[cfg(test)]
	fn apply(&mut self, sink: &impl Sink<B, T>) where B: PartialEq {
		self.apply_to(sink, "test");
	}

	/// Apply in call order. Only consecutive arena buffers can share a copy.
	pub(super) fn apply_to(&mut self, sink: &impl Sink<B, T>, route: &'static str) where B: PartialEq {
		let merge = batch::enabled() && crate::devtune::f32("submit_merge", 1.) > 0.5;
		self.apply_mode(sink, merge, route);
	}

	fn apply_mode(&mut self, sink: &impl Sink<B, T>, merge: bool, route: &'static str) where B: PartialEq {
		let total = self.ops.len();
		let mut trace = trace::enabled().then(|| trace::Trace::new(route, total, &self.data));
		let timed = trace::event("q_apply", route, total);
		let mut ops = self.ops.drain(..);
		while let Some(mut op) = ops.next() {
			let index = total - ops.len() - 1;
			if merge {
				let extra = batch::extend(&mut op, ops.as_slice(), sink);
				if extra != 0 { drop(ops.nth(extra - 1)); }
			}
			let sample = trace.as_mut().map(|t| t.start(&op, index));
			match op {
				Op::Buf { buf, offset, at, len, .. } => sink.buffer(&buf, offset, &self.data[at..at + len]),
				Op::Tex { tex, meta, at, len, .. } => sink.texture(&tex, &meta, &self.data[at..at + len]),
				Op::Staged { view, .. } => drop(view),
                #[cfg(feature = "scene-winner")]
                Op::MoveIndices { job, .. } => job.submit(),
				#[cfg(feature = "scene-winner")]
				Op::Shared { buf, offset, data, .. } => sink.buffer(&buf, offset, data.bytes()),
				Op::Own { buf, offset, data, .. } => {
					sink.buffer(&buf, offset, &data);
					self.spent.push(data);
				}
				Op::OwnTex { tex, meta, data, back, .. } => {
					sink.texture(&tex, &meta, &data);
					self.spent_tex.push((data, back));
				}
			}
			if let (Some(t), Some(sample)) = (&mut trace, sample) { t.finish(sample); }
		}
		drop(ops);
		drop(timed);
		if let Some(t) = trace { t.report(); }
		self.last_fill = self.data.len();
		self.data.clear();
		self.tex_ops = 0;
		self.own_bytes = 0;
	}
}

/// The writes made since the last hand-over (any thread), plus spare lists and byte buffers so a frame allocates nothing.
pub(super) struct Pending<B, T> {
	settlement: settle::Settlement,
	cur: Mutex<WriteList<B, T>>,
	spare: Mutex<Vec<WriteList<B, T>>>,
	scratch: Mutex<Vec<Vec<u8>>>,
}

impl<B, T> Default for Pending<B, T> {
	fn default() -> Self {
		Pending { settlement: settle::Settlement::default(), cur: Mutex::new(WriteList::default()), spare: Mutex::new(Vec::new()), scratch: Mutex::new(Vec::new()) }
	}
}

fn lock<X>(m: &Mutex<X>) -> std::sync::MutexGuard<'_, X> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

impl<B: Clone, T: Clone> Pending<B, T> {
	/// Appends a buffer write (an empty one is dropped: wgpu ignores it too).
	#[track_caller]
	pub(super) fn write_buffer(&self, buf: &B, offset: u64, bytes: &[u8]) {
		if !bytes.is_empty() {
			lock(&self.cur).push_buffer(buf.clone(), offset, bytes);
		}
	}

	#[track_caller]
	pub(super) fn write_texture(&self, tex: &T, meta: TexMeta, bytes: &[u8]) {
		lock(&self.cur).push_texture(tex.clone(), meta, bytes);
	}

	// Charge the same logical bytes as a copied write, including repeated
	// uses of one allocation. No payload survives apply in the spare list.
	#[cfg(feature = "scene-winner")]
	#[track_caller]
	pub(super) fn write_shared<P: bytemuck::Pod + Send + Sync>(
		&self, buf: &B, offset: u64, data: &std::sync::Arc<Vec<P>>,
	) {
		let len = std::mem::size_of_val(data.as_slice());
		if len == 0 { return; }
		let mut list = lock(&self.cur);
		list.own_bytes += len;
		list.ops.push(Op::Shared { buf: buf.clone(), offset, data: data.clone(), site: Location::caller() });
	}

	/// Bytes of the writes listed since the last hand-over (`Presenter::settle_listed`: a list that is never handed over, because frames
	/// are skipped, must not grow without end).
	pub(super) fn listed_bytes(&self) -> usize {
		let cur = lock(&self.cur);
		cur.data.len() + cur.own_bytes
	}

	/// Appends a buffer write whose bytes are moved in (a big deferred view); an empty one is dropped like in `write_buffer`.
	#[cfg(any(feature = "scene-winner", test))]
	#[track_caller]
	fn write_owned(&self, buf: &B, offset: u64, data: Vec<u8>) {
		if data.is_empty() {
			self.give_back(data);
		} else {
			lock(&self.cur).push_owned(buf.clone(), offset, data, Location::caller());
		}
	}

	/// [b108 F2] Appends a texture write whose bytes are moved in (a whole picture the caller is done with): applied like
	/// `write_texture`, then the buffer goes to `back` (the owner's pool) when the list is recycled. An empty one goes back at once.
	#[track_caller]
	pub(super) fn write_texture_owned(&self, tex: &T, meta: TexMeta, data: Vec<u8>, back: fn(Vec<u8>)) {
		if data.is_empty() {
			back(data);
		} else {
			lock(&self.cur).push_texture_owned(tex.clone(), meta, data, back);
		}
	}

	/// Drops the pending texture writes `hit` selects (not yet taken by a hand-over); returns how many. [b108 F2] The moved-in buffers
	/// of the dropped writes go back to their owners at once.
	pub(super) fn cancel_textures(&self, hit: impl FnMut(&T) -> bool) -> usize {
		let (n, spent) = {
			let mut cur = lock(&self.cur);
			let n = cur.cancel_textures(hit);
			(n, std::mem::take(&mut cur.spent_tex))
		};
		for (v, back) in spent {
			back(v);
		}
		n
	}

	/// Everything pending, in order (None when nothing is); later writes go into a new list.
	pub(super) fn take(&self) -> Option<WriteList<B, T>> {
		let mut cur = lock(&self.cur);
		if cur.is_empty() {
			return None;
		}
		let fresh = lock(&self.spare).pop().unwrap_or_default();
		Some(std::mem::replace(&mut *cur, fresh))
	}

	/// Hands an applied (empty) list back for reuse.
	pub(super) fn recycle(&self, mut list: WriteList<B, T>) {
		for v in list.spent.drain(..) {
			self.give_back(v);
		}
		for (v, back) in list.spent_tex.drain(..) {
			back(v);
		}
		if !list.is_empty() {
			return;
		}
		list.trim();
		let bounded = reuse::bounded();
		let mut spare = lock(&self.spare);
		if spare.len() < 4 && (!bounded || reuse::fits(reuse::LIST_BYTES, list.storage(), spare.iter().map(WriteList::storage))) {
			spare.push(list);
		}
	}

	#[cfg(test)]
	fn flush(&self, sink: &impl Sink<B, T>) where B: PartialEq {
		self.flush_to(sink, "test");
	}

	pub(super) fn flush_to(&self, sink: &impl Sink<B, T>, route: &'static str) where B: PartialEq {
		if let Some(mut list) = self.take() {
			list.apply_to(sink, route);
			self.recycle(list);
		}
	}

	/// A byte buffer of `n` bytes (reused from an earlier view). [b106 FPS2, review b104 RV1b-F2] Not zeroed (only the part a
	/// reused buffer did not have yet): like wgpu's own staging view (`Queue::write_buffer_with` hands out unzeroed memory, see
	/// gpu/ovwrite.rs), the caller writes every byte of the range (the one caller, gpuskin.rs `write_jobs`, fills its gapless jobs).
	fn scratch(&self, n: usize) -> Vec<u8> {
		let mut v = {
			// The smallest kept buffer that holds `n` bytes, else the biggest (small and moved big views share the pool).
			let mut s = lock(&self.scratch);
			let fit = (0..s.len()).filter(|&i| s[i].capacity() >= n).min_by_key(|&i| s[i].capacity());
			let pick = fit.or_else(|| (0..s.len()).max_by_key(|&i| s[i].capacity()));
			pick.map(|i| s.swap_remove(i)).unwrap_or_default()
		};
		if v.len() >= n {
			v.truncate(n);
		} else {
			v.resize(n, 0);
		}
		v
	}

	fn give_back(&self, mut v: Vec<u8>) {
		let used = v.len();
		trim(&mut v, used);
		let bounded = reuse::bounded();
		let mut s = lock(&self.scratch);
		if s.len() < 8 && (!bounded || reuse::fits(reuse::SCRATCH_BYTES, v.capacity(), s.iter().map(Vec::capacity))) {
			s.push(v);
		}
	}
}

/// A deferred `Queue::write_buffer_with`: the caller fills `slice(..)`, the write is made (ordered) when the view is dropped.
pub(super) struct DeferredView<'a, B: Clone, T: Clone> {
	pending: &'a Pending<B, T>,
	site: trace::Site,
	buf: B,
	offset: u64,
	data: Vec<u8>,
}

impl<'a, B: Clone, T: Clone> DeferredView<'a, B, T> {
	#[track_caller]
	pub(super) fn new(pending: &'a Pending<B, T>, buf: &B, offset: u64, size: usize) -> Self {
		DeferredView { pending, buf: buf.clone(), offset, data: pending.scratch(size), site: Location::caller() }
	}

	pub(super) fn slice<S: RangeBounds<usize>>(&mut self, bounds: S) -> wgpu::WriteOnly<'_, [u8]> {
		wgpu::WriteOnly::from_mut(&mut self.data[..]).into_slice(bounds)
	}
}

impl<B: Clone, T: Clone> Drop for DeferredView<'_, B, T> {
	fn drop(&mut self) {
		let data = std::mem::take(&mut self.data);
		if data.len() >= OWN_MIN {
			lock(&self.pending.cur).push_owned(self.buf.clone(), self.offset, data, self.site);
		} else {
			if !data.is_empty() {
				lock(&self.pending.cur).push_buffer_at(self.buf.clone(), self.offset, &data, self.site);
			}
			self.pending.give_back(data);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::cell::RefCell;

	/// Records what reaches the "queue" and in which order, as (target, offset or mip, bytes).
	#[derive(Default)]
	pub(super) struct Rec(pub(super) RefCell<Vec<(u32, u64, Vec<u8>)>>);

	impl Sink<u32, u32> for Rec {
		fn buffer(&self, buf: &u32, offset: u64, data: &[u8]) {
			self.0.borrow_mut().push((*buf, offset, data.to_vec()));
		}

		fn texture(&self, tex: &u32, m: &TexMeta, data: &[u8]) {
			self.0.borrow_mut().push((1000 + *tex, m.mip_level as u64, data.to_vec()));
		}
	}

	pub(super) fn meta(mip: u32) -> TexMeta {
		TexMeta {
			mip_level: mip,
			origin: wgpu::Origin3d::ZERO,
			aspect: wgpu::TextureAspect::All,
			layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
			size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
		}
	}

	/// Writes reach the sink in the order they were made, buffers and textures mixed, and each with its own bytes.
	#[test]
	fn writes_are_applied_in_call_order() {
		let p: Pending<u32, u32> = Pending::default();
		p.write_buffer(&1, 0, &[1, 2, 3, 4]);
		p.write_texture(&7, meta(2), &[9, 9, 9, 9]);
		p.write_buffer(&1, 0, &[5, 6, 7, 8]); // the same target again: the later bytes must win
		p.write_buffer(&2, 16, &[0xaa; 8]);
		let rec = Rec::default();
		p.flush(&rec);
		let got = rec.0.into_inner();
		assert_eq!(got, vec![(1, 0, vec![1, 2, 3, 4]), (1007, 2, vec![9; 4]), (1, 0, vec![5, 6, 7, 8]), (2, 16, vec![0xaa; 8])]);
	}

	/// The hand-over takes the list: a write made after `take` is NOT in it (it belongs to the next frame), and the two lists applied
	/// one after the other give the order of the calls.
	#[test]
	fn a_write_after_the_take_belongs_to_the_next_list() {
		let p: Pending<u32, u32> = Pending::default();
		p.write_buffer(&1, 0, &[1; 4]);
		let mut frame_n = p.take().expect("frame N's writes");
		p.write_buffer(&1, 0, &[2; 4]); // frame N+1, made while frame N is still being submitted
		assert_eq!(frame_n.len(), 1);
		let rec = Rec::default();
		frame_n.apply(&rec);
		assert_eq!(rec.0.borrow().len(), 1, "frame N+1's write must not be applied with frame N's list");
		p.recycle(frame_n);
		p.flush(&rec);
		assert_eq!(rec.0.into_inner(), vec![(1, 0, vec![1; 4]), (1, 0, vec![2; 4])]);
	}

	/// `sync` before a render-thread submit = `flush`: everything made before it is applied, then nothing is left (nothing applied twice).
	#[test]
	fn a_flush_applies_everything_once() {
		let p: Pending<u32, u32> = Pending::default();
		for k in 0..5u8 {
			p.write_buffer(&3, k as u64 * 4, &[k; 4]);
		}
		let rec = Rec::default();
		p.flush(&rec);
		p.flush(&rec);
		assert!(p.take().is_none());
		let got = rec.0.into_inner();
		let mut offset = 0;
		for (buf, at, bytes) in got {
			assert_eq!((buf, at), (3, offset));
			for byte in bytes {
				assert_eq!(byte, (offset / 4) as u8);
				offset += 1;
			}
		}
		assert_eq!(offset, 20);
	}

	/// Nothing pending: `take` is None (the hand-over of a frame without writes costs nothing) and empty writes are not kept.
	#[test]
	fn an_empty_list_takes_nothing() {
		let p: Pending<u32, u32> = Pending::default();
		assert!(p.take().is_none());
		p.write_buffer(&1, 0, &[]);
		assert!(p.take().is_none());
	}

	/// A deferred `write_buffer_with` is ordered where its view is dropped, carries what the caller wrote, and a recycled arena is empty.
	#[test]
	fn a_view_is_ordered_at_its_drop() {
		let p: Pending<u32, u32> = Pending::default();
		p.write_buffer(&1, 0, &[1; 4]);
		{
			let mut v = DeferredView::new(&p, &2, 8, 4);
			v.slice(..).copy_from_slice(&[7, 8, 9, 10]);
			p.write_buffer(&3, 0, &[3; 4]); // made while the view is open: before the view's write
		}
		p.write_buffer(&1, 4, &[4; 4]);
		let mut l = p.take().unwrap();
		let rec = Rec::default();
		l.apply(&rec);
		assert_eq!(rec.0.into_inner(), vec![(1, 0, vec![1; 4]), (3, 0, vec![3; 4]), (2, 8, vec![7, 8, 9, 10]), (1, 4, vec![4; 4])]);
		assert!(l.is_empty() && l.data.is_empty());
		p.recycle(l);
		let again = DeferredView::new(&p, &2, 0, 4);
		assert_eq!(again.data.len(), 4, "a reused view buffer has the view's size (its bytes are the caller's to write)");
	}

	/// [b106 FPS2] A big view's buffer is moved into the list: ordered at its drop like a small one, counted by `listed_bytes`, applied
	/// with its bytes, and handed back for the next view by `recycle`.
	#[test]
	fn a_big_view_is_moved_in_order_and_recycled() {
		let p: Pending<u32, u32> = Pending::default();
		p.write_buffer(&1, 0, &[1; 4]);
		{
			let mut v = DeferredView::new(&p, &2, 8, OWN_MIN);
			v.slice(..).copy_from_slice(&vec![5u8; OWN_MIN]);
			p.write_buffer(&3, 0, &[3; 4]);
		}
		{
			let mut v = DeferredView::new(&p, &4, 0, 16);
			v.slice(..).copy_from_slice(&[6u8; 16]);
		}
		assert_eq!(p.listed_bytes(), 4 + 4 + OWN_MIN + 16);
		let rec = Rec::default();
		p.flush(&rec);
		assert_eq!(rec.0.into_inner(), vec![(1, 0, vec![1; 4]), (3, 0, vec![3; 4]), (2, 8, vec![5u8; OWN_MIN]), (4, 0, vec![6u8; 16])]);
		assert_eq!(p.listed_bytes(), 0);
		let back = lock(&p.scratch);
		assert!(back.iter().any(|v| v.capacity() >= OWN_MIN), "the moved buffer is reused");
	}

	/// Records nothing (for the size tests).
	struct Null;

	impl Sink<u32, u32> for Null {
		fn buffer(&self, _: &u32, _: u64, _: &[u8]) {}

		fn texture(&self, _: &u32, _: &TexMeta, _: &[u8]) {}
	}

	/// An arena that carried a 9 MB frame keeps its capacity for that frame, is trimmed when it is recycled after a small one, and then
	/// stays put (no reallocation per frame). The view scratch buffers follow the same rule.
	#[test]
	fn a_peak_arena_is_trimmed_once_its_frames_are_small_again() {
		let p: Pending<u32, u32> = Pending::default();
		let mut peak: WriteList<u32, u32> = WriteList::default();
		peak.push_buffer(1, 0, &vec![7u8; 9 << 20]);
		peak.apply(&Null);
		p.recycle(peak);
		let mut l = lock(&p.spare).pop().unwrap();
		assert!(l.data.capacity() >= 9 << 20, "the list that carried the peak keeps what it used");
		l.push_buffer(1, 0, &[1; 64]);
		l.apply(&Null);
		p.recycle(l);
		let mut l = lock(&p.spare).pop().unwrap();
		let small = l.data.capacity();
		assert!((1 << 20..4 << 20).contains(&small), "trimmed to about twice the small frame, at least 1 MB: {small}");
		for k in 0..3u8 {
			l.push_buffer(1, 0, &[k; 64]);
			l.apply(&Null);
			l.trim();
			assert_eq!(l.data.capacity(), small, "no reallocation per frame");
		}
		let mut v = Vec::with_capacity(9 << 20);
		v.resize(100, 0u8);
		p.give_back(v);
		assert!(lock(&p.scratch).pop().unwrap().capacity() < 4 << 20, "a peak scratch buffer is trimmed too");
	}

	/// A whole-texture write made outside the list (the overlay helper) drops the earlier listed writes to that texture and nothing else.
	#[test]
	fn a_listed_texture_write_can_be_cancelled_by_its_target() {
		let p: Pending<u32, u32> = Pending::default();
		assert_eq!(p.cancel_textures(|_| true), 0, "nothing listed");
		p.write_buffer(&1, 0, &[1; 4]);
		assert_eq!(p.cancel_textures(|_| true), 0, "buffer writes are never cancelled");
		p.write_texture(&7, meta(0), &[9; 4]);
		p.write_texture(&8, meta(1), &[8; 4]);
		p.write_texture(&7, meta(2), &[7; 4]);
		p.write_buffer(&2, 0, &[2; 4]);
		assert_eq!(p.cancel_textures(|t| *t == 7), 2);
		let rec = Rec::default();
		p.flush(&rec);
		assert_eq!(rec.0.into_inner(), vec![(1, 0, vec![1; 4]), (1008, 1, vec![8; 4]), (2, 0, vec![2; 4])]);
		p.write_texture(&7, meta(0), &[5; 4]);
		assert_eq!(p.cancel_textures(|t| *t == 7), 1);
		assert!(lock(&p.cur).data.is_empty(), "an emptied list gives its bytes up");
		assert!(p.take().is_none());
	}

	/// Writes from several threads are all kept (none lost), and a thread's own writes stay in its order.
	#[test]
	fn writes_from_several_threads_are_all_kept_in_thread_order() {
		let p: Pending<u32, u32> = Pending::default();
		std::thread::scope(|s| {
			for t in 0..4u32 {
				let p = &p;
				s.spawn(move || {
					for k in 0..200u64 {
						p.write_buffer(&t, k * 4, &(k as u32).to_le_bytes());
					}
				});
			}
		});
		let rec = Rec::default();
		p.flush(&rec);
		let got = rec.0.into_inner();
		assert_eq!(got.iter().map(|w| w.2.len()).sum::<usize>(), 800 * 4);
		for t in 0..4u32 {
			let mut k = 0u32;
			for (_, at, bytes) in got.iter().filter(|w| w.0 == t) {
				assert_eq!(*at, u64::from(k) * 4);
				for word in bytes.chunks(4) {
					assert_eq!(word, k.to_le_bytes());
					k += 1;
				}
			}
			assert_eq!(k, 200);
		}
	}

	/// ntex: frames that are never handed over (skipped) do not grow the list without end: past `LISTED_CAP` it is applied (in order,
	/// once), so the arena stays near the cap; a skipped frame's writes are applied at once.
	#[test]
	fn skipped_frames_never_pile_up_the_list() {
		let p: Pending<u32, u32> = Pending::default();
		let rec = Rec::default();
		let chunk = vec![7u8; 16 << 20];
		let mut peak = 0;
		for frame in 0..100u64 {
			p.write_buffer(&1, frame, &chunk);
			if must_settle(p.listed_bytes(), false) {
				p.flush(&rec);
			}
			peak = peak.max(p.listed_bytes());
		}
		assert!(peak <= LISTED_CAP, "listed {peak} bytes");
		assert!(p.listed_bytes() > 0, "below the cap the writes wait for their hand-over");
		assert!(must_settle(1, true) && !must_settle(0, true) && !must_settle(LISTED_CAP, false) && must_settle(LISTED_CAP + 1, false));
		p.flush(&rec);
		assert_eq!(p.listed_bytes(), 0);
		let offs: Vec<u64> = rec.0.borrow().iter().map(|w| w.1).collect();
		assert_eq!(offs, (0..100u64).collect::<Vec<_>>(), "every write applied once, in call order");
	}

	thread_local! {
		/// [b108 F2] The buffers `back_rec` was given (per test thread: the tests run in parallel).
		static BACK: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
	}

	fn back_rec(v: Vec<u8>) {
		BACK.with(|b| b.borrow_mut().push(v));
	}

	fn backs() -> Vec<Vec<u8>> {
		BACK.with(|b| std::mem::take(&mut *b.borrow_mut()))
	}

	/// [b108 F2] A moved-in texture write reaches the sink exactly as the copied one would: same target, place and bytes, in call order
	/// among the other writes; it is counted by `listed_bytes`, and its buffer goes back to its owner once the list is recycled (not before).
	#[test]
	fn an_owned_texture_write_equals_the_copied_one() {
		let pic: Vec<u8> = (0..4096u32).map(|i| (i * 7 + 3) as u8).collect();
		let run = |owned: bool| {
			let p: Pending<u32, u32> = Pending::default();
			p.write_buffer(&1, 0, &[1; 4]);
			if owned {
				p.write_texture_owned(&9, meta(0), pic.clone(), back_rec);
			} else {
				p.write_texture(&9, meta(0), &pic);
			}
			p.write_texture(&9, meta(1), &[2; 4]); // a later write to the same texture stays after it
			p.write_buffer(&2, 8, &[3; 4]);
			assert_eq!(p.listed_bytes(), 4 + pic.len() + 4 + 4);
			let mut l = p.take().unwrap();
			let rec = Rec::default();
			l.apply(&rec);
			assert!(backs().is_empty(), "the buffer is not given back before the list is recycled");
			p.recycle(l);
			assert_eq!(p.listed_bytes(), 0);
			rec.0.into_inner()
		};
		let copied = run(false);
		assert!(backs().is_empty(), "the copy path gives nothing back");
		assert_eq!(run(true), copied);
		assert_eq!(backs(), vec![pic.clone()], "the moved buffer goes back once, whole");
		assert_eq!(copied[1], (1009, 0, pic));
	}

	/// [b108 F2] A buffer given back and reused for the next (smaller, different) picture carries only that picture: nothing of the
	/// earlier one reaches the texture; a cancelled owned write is not applied and its buffer goes back at once; an empty one is
	/// handed back without a write.
	#[test]
	fn a_reused_owned_buffer_never_leaks_the_old_picture() {
		let p: Pending<u32, u32> = Pending::default();
		let rec = Rec::default();
		p.write_texture_owned(&9, meta(0), vec![0xaa; 64], back_rec);
		p.flush(&rec);
		let mut spare = backs().pop().expect("given back");
		let cap = spare.capacity();
		spare.clear(); // what gscap::hd_buf does with a given-back buffer
		spare.extend_from_slice(&[0x11; 16]);
		assert_eq!(spare.capacity(), cap, "reused, not reallocated");
		p.write_texture_owned(&9, meta(0), spare, back_rec);
		p.flush(&rec);
		assert_eq!(rec.0.borrow()[1], (1009, 0, vec![0x11; 16]), "only the new picture's bytes");
		assert_eq!(backs().len(), 1);
		p.write_texture_owned(&9, meta(0), vec![0x22; 8], back_rec);
		p.write_texture_owned(&8, meta(0), vec![0x33; 8], back_rec);
		assert_eq!(p.cancel_textures(|t| *t == 9), 1);
		assert_eq!(backs(), vec![vec![0x22; 8]], "a cancelled buffer goes back at once");
		assert_eq!(p.listed_bytes(), 8);
		p.write_texture_owned(&9, meta(0), Vec::new(), back_rec);
		assert_eq!(backs().len(), 1, "an empty buffer goes straight back");
		p.flush(&rec);
		let got = rec.0.into_inner();
		assert_eq!(got.len(), 3);
		assert_eq!(got[2], (1008, 0, vec![0x33; 8]));
		assert_eq!(backs(), vec![vec![0x33; 8]]);
	}
}
