//! What the console's picture is made of, in the order the game sent it: uploads, palette loads, copies and prims with their registers.
//! `gsfull::gs_queue::Queue` writes it down (the front end's own reading of the packets, so nothing is parsed twice), `Fine::field` draws it.
use bytemuck::{Pod, Zeroable};

/// One vertex as the GS got it (12.4 fixed point window coordinates).
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable, PartialEq, Debug)]
pub struct FVtx {
	pub x: u16,
	pub y: u16,
	pub z: u32,
	pub rgba: [u8; 4],
	pub s: f32,
	pub t: f32,
	pub q: f32,
	pub u: u16,
	pub v: u16,
	/// Fog (bits 0..7).
	pub f: u32,
}

/// The registers one run of prims is drawn with (GS words; numbers already cut out of FRAME, ZBUF, XYOFFSET and SCISSOR).
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable, PartialEq, Debug)]
pub struct FCtx {
	/// PRIM / PRMODE bits: IIP 3, TME 4, FGE 5, ABE 6, FST 8.
	pub at: u64,
	pub tex0: u64,
	pub tex1: u64,
	pub mip1: u64,
	pub mip2: u64,
	pub clamp: u64,
	pub alpha: u64,
	pub test: u64,
	pub texa: u64,
	pub fogcol: u64,
	/// Frame base (blocks), width (64 pixels), format, write mask.
	pub fbp: u32,
	pub fbw: u32,
	pub fpsm: u32,
	pub fbmsk: u32,
	/// Which depth buffer, its largest value, and whether the draw writes it.
	pub zbuf: u32,
	pub zmax: u32,
	pub zwrite: u32,
	pub clut_off: u32,
	pub ofx: i32,
	pub ofy: i32,
	/// x0, x1, y0, y1 (inclusive).
	pub sc: [i32; 4],
	/// FBA bit 0, PABE bit 1, COLCLAMP bit 2.
	pub bits: u32,
	pub pad: u32,
}

impl FCtx {
	pub fn tme(&self) -> bool {
		self.at & 0x10 != 0
	}
	pub fn iip(&self) -> bool {
		self.at & 8 != 0
	}
	pub fn fge(&self) -> bool {
		self.at & 0x20 != 0
	}
	pub fn abe(&self) -> bool {
		self.at & 0x40 != 0
	}
	pub fn fst(&self) -> bool {
		self.at & 0x100 != 0
	}
	pub fn tpsm(&self) -> u32 {
		(self.tex0 >> 20 & 0x3f) as u32
	}
	pub fn tbp(&self) -> u32 {
		(self.tex0 & 0x3fff) as u32
	}
	pub fn tbw(&self) -> u32 {
		(self.tex0 >> 14 & 0x3f) as u32
	}
	/// Texture size.
	pub fn tsize(&self) -> (u32, u32) {
		(1 << (self.tex0 >> 26 & 0xf).min(10), 1 << (self.tex0 >> 30 & 0xf).min(10))
	}
}

/// A rectangle of local memory: base (blocks), width (64 pixels), format, x, y, w, h.
pub type Rect = [u32; 7];

pub enum Op {
	/// Host to local: BITBLTBUF, TRXPOS, TRXREG, the position the data starts at, the data.
	Upload { bb: u64, pos: u64, rr: u64, at: (u32, u32), data: Vec<u128> },
	Copy { bb: u64, pos: u64, rr: u64 },
	Clut { cbp: u32, cfmt: u32, t4: bool, off: u32, texa: u64 },
	/// Prims `first .. first + n` of `Stream::prims`, with `ctxs[ctx]`.
	Draw { ctx: u32, first: u32, n: u32 },
	/// The game reads a finished picture back / puts it where it was (`gsfull/gs/download.rs`).
	Keep(Rect),
	Back(Rect),
}

#[derive(Default)]
pub struct Stream {
	pub ops: Vec<Op>,
	pub ctxs: Vec<FCtx>,
	/// GS primitive type (0..=6) and its vertices.
	pub prims: Vec<(u32, [FVtx; 3])>,
	/// The next prim starts a run of its own.
	pub fresh: bool,
}

impl Stream {
	pub fn clear(&mut self) {
		self.ops.clear();
		self.ctxs.clear();
		self.prims.clear();
		self.fresh = true;
	}

	pub fn draw(&mut self, cx: impl FnOnce() -> FCtx, ty: u32, v: [FVtx; 3]) {
		if self.fresh || self.ctxs.is_empty() {
			self.ctxs.push(cx());
			self.fresh = false;
		} else if let Some(Op::Draw { n, .. }) = self.ops.last_mut() {
			*n += 1;
			self.prims.push((ty, v));
			return;
		}
		self.ops.push(Op::Draw { ctx: self.ctxs.len() as u32 - 1, first: self.prims.len() as u32, n: 1 });
		self.prims.push((ty, v));
	}

	/// The stream as bytes (find-out dumps: `RAC_PS2_DUMP`).
	pub fn save(&self) -> Vec<u8> {
		let mut b = Vec::new();
		let w = |b: &mut Vec<u8>, v: &[u64]| v.iter().for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
		w(&mut b, &[self.ops.len() as u64, self.ctxs.len() as u64, self.prims.len() as u64]);
		for o in &self.ops {
			match o {
				Op::Upload { bb, pos, rr, at, data } => {
					w(&mut b, &[0, *bb, *pos, *rr, at.0 as u64, at.1 as u64, data.len() as u64]);
					data.iter().for_each(|q| b.extend_from_slice(&q.to_le_bytes()));
				}
				Op::Copy { bb, pos, rr } => w(&mut b, &[1, *bb, *pos, *rr]),
				Op::Clut { cbp, cfmt, t4, off, texa } => w(&mut b, &[2, *cbp as u64, *cfmt as u64, *t4 as u64, *off as u64, *texa]),
				Op::Draw { ctx, first, n } => w(&mut b, &[3, *ctx as u64, *first as u64, *n as u64]),
				Op::Keep(r) | Op::Back(r) => {
					w(&mut b, &[if matches!(o, Op::Keep(_)) { 4 } else { 5 }]);
					w(&mut b, &r.map(|x| x as u64));
				}
			}
		}
		self.ctxs.iter().for_each(|c| b.extend_from_slice(bytemuck::bytes_of(c)));
		for (t, v) in &self.prims {
			b.extend_from_slice(&t.to_le_bytes());
			b.extend_from_slice(bytemuck::bytes_of(v));
		}
		b
	}

	pub fn load(b: &[u8]) -> Option<Stream> {
		let p = std::cell::Cell::new(0usize);
		let take = |n: usize| -> Option<&[u8]> {
			let s = b.get(p.get()..p.get() + n)?;
			p.set(p.get() + n);
			Some(s)
		};
		let w = || -> Option<u64> { Some(u64::from_le_bytes(take(8)?.try_into().ok()?)) };
		let (no, nc, np) = (w()?, w()?, w()?);
		let mut s = Stream::default();
		for _ in 0..no {
			let o = match w()? {
				0 => {
					let (bb, pos, rr, x, y, n) = (w()?, w()?, w()?, w()?, w()?, w()?);
					let mut data = Vec::with_capacity(n as usize);
					for _ in 0..n {
						let lo = w()? as u128;
						data.push(lo | (w()? as u128) << 64);
					}
					Op::Upload { bb, pos, rr, at: (x as u32, y as u32), data }
				}
				1 => Op::Copy { bb: w()?, pos: w()?, rr: w()? },
				2 => Op::Clut { cbp: w()? as u32, cfmt: w()? as u32, t4: w()? != 0, off: w()? as u32, texa: w()? },
				3 => Op::Draw { ctx: w()? as u32, first: w()? as u32, n: w()? as u32 },
				k => {
					let mut r = [0u32; 7];
					for x in r.iter_mut() {
						*x = w()? as u32;
					}
					if k == 4 { Op::Keep(r) } else { Op::Back(r) }
				}
			};
			s.ops.push(o);
		}
		for _ in 0..nc {
			s.ctxs.push(bytemuck::pod_read_unaligned(take(size_of::<FCtx>())?));
		}
		for _ in 0..np {
			let t = u32::from_le_bytes(take(4)?.try_into().ok()?);
			s.prims.push((t, bytemuck::pod_read_unaligned(take(size_of::<[FVtx; 3]>())?)));
		}
		Some(s)
	}
}
