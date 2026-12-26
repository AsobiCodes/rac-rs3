//! The software GS's side of the finer picture (crate::gsfine): the queue writes down what it is given, in order, and may leave the drawing out.
use super::gs::{Gs, Vtx};
use super::gs_mem::{luts, wr_px};
use super::gs_queue::Queue;
use super::gs_raster::{Ctx, Prim};
use crate::gsfine::side::Tap;
use crate::gsfine::stream::{FCtx, FVtx, Op, Rect, Stream};

/// What the queue keeps for it (None: off, one test per call).
pub struct FineTap {
	pub s: Box<Stream>,
	/// The software GS draws nothing (uploads and copies still reach its memory).
	pub skip: bool,
	/// The stream goes over in parts while the field is still read (gsfine/side.rs).
	pub side: Option<Tap>,
}

fn vtx(v: &Vtx) -> FVtx {
	FVtx { x: v.x, y: v.y, z: v.z, rgba: v.rgba, s: v.s, t: v.t, q: v.q, u: v.u, v: v.v, f: v.f as u32 }
}

fn ctx(c: &Ctx) -> FCtx {
	FCtx {
		at: c.at,
		tex0: c.tex0,
		tex1: c.tex1,
		mip1: c.mip1,
		mip2: c.mip2,
		clamp: c.clamp,
		alpha: c.alpha,
		test: c.test,
		texa: c.texa,
		fogcol: c.fogcol,
		fbp: c.fbp,
		fbw: c.fbw,
		fpsm: c.fpsm,
		fbmsk: c.fbmsk,
		zbuf: c.zplane,
		zmax: c.zmask,
		zwrite: c.zwrite as u32,
		clut_off: c.clut_off,
		ofx: c.ofx,
		ofy: c.ofy,
		sc: c.sc,
		bits: c.fba as u32 | (c.pabe as u32) << 1 | (c.colclamp as u32) << 2,
		pad: 0,
	}
}

impl FineTap {
	/// One prim; true: the software GS leaves it out.
	#[inline]
	pub fn prim(&mut self, cx: &Ctx, p: &Prim) -> bool {
		self.s.draw(|| ctx(cx), p.ty as u32, [vtx(&p.v[0]), vtx(&p.v[1]), vtx(&p.v[2])]);
		self.skip
	}

	/// Data of a transfer that goes through at once, a quadword at a time.
	pub fn direct(&mut self, bb: u64, pos: u64, rr: u64, at: (u32, u32), q: u128, joined: bool) {
		if let Some(Op::Upload { data, bb: b, pos: p, rr: r, .. }) = self.s.ops.last_mut().filter(|_| joined) {
			if (*b, *p, *r) == (bb, pos, rr) {
				data.push(q);
				return;
			}
		}
		self.s.ops.push(Op::Upload { bb, pos, rr, at, data: vec![q] });
	}
}

impl Queue {
	pub fn fine_set(&mut self, on: bool, skip: bool) {
		if on && self.fine.is_none() {
			self.forget_clut(); // the first palette load must be written down
		}
		match (&mut self.fine, on) {
			(Some(f), true) => f.skip = skip,
			(f, true) => *f = Some(FineTap { s: Box::new(Stream { fresh: true, ..Default::default() }), skip, side: None }),
			(f, false) => *f = None,
		}
	}
}

impl Gs {
	/// [PC] The next fields are written down for the finer picture (`on`); `skip`: and not drawn here.
	pub fn fine_stream(&mut self, on: bool, skip: bool) {
		self.queue.fine_set(on, skip);
	}

	/// The stream since the last call.
	pub fn fine_take(&mut self) -> Option<Box<Stream>> {
		let f = self.queue.fine.as_mut()?;
		Some(std::mem::replace(&mut f.s, Box::new(Stream { fresh: true, ..Default::default() })))
	}

	pub fn fine_side(&mut self, t: Option<Tap>) -> Option<Tap> {
		self.queue.fine.as_mut().and_then(|f| std::mem::replace(&mut f.side, t))
	}

	/// Between two stretches of a field.
	pub(super) fn fine_pump(&mut self) {
		if let Some(FineTap { s, side: Some(t), .. }) = self.queue.fine.as_mut() {
			t.pump(s);
		}
	}

	/// The buffers of a drawn stream come back.
	pub fn fine_give(&mut self, mut s: Box<Stream>) {
		s.clear();
		if let Some(f) = self.queue.fine.as_mut().filter(|f| f.s.ops.is_empty()) {
			f.s = s;
		}
	}

	pub(super) fn fine_kept(&mut self, r: Rect, back: bool) {
		if let Some(f) = self.queue.fine.as_mut() {
			f.s.ops.push(if back { Op::Back(r) } else { Op::Keep(r) });
		}
	}

	/// The frames and read-back pictures only the finer picture has come into this GS's memory (gsfine/leave.rs).
	pub fn fine_leave(&mut self, mem: &[(Rect, Vec<u32>)], back: &[(Rect, Vec<u32>)]) {
		self.flush_all();
		self.finish();
		let (l, m) = (luts(), self.fine_mem());
		for ([bp, bw, psm, x, y, w, _], px) in mem {
			for (i, v) in px.iter().enumerate() {
				// SAFETY: `m` is the whole 4 MB and nothing is queued (`finish`).
				unsafe { wr_px(m, l, *psm, *bp, *bw, x + i as u32 % w, y + i as u32 / w, *v) };
			}
		}
		back.iter().for_each(|(r, px)| self.snap_part(r, px));
	}
}
