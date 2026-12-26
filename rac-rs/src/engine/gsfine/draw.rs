//! One field's stream as draws of the fine picture (mod.rs has the outline).
use super::FinePic;
use super::blend::{self, ALL, Mix, Pass};
use super::gpu::{COLOUR, Card, DEPTH, Kit, Params, Step};
use super::shape::{self, Box16, GV};
use super::stream::{FCtx, FVtx, Op, Rect, Stream};
use super::target::{Map, PAGES, Target};
use super::tex::{Cache, Pic, make};
use crate::gsfull::gs_mem::{Trx, clut_read, local_copy, luts, put_run, rd_px, span, wr_px};
use std::collections::HashMap;
use std::sync::Arc;

/// The buffer the TV shows: FBP (blocks), FBW, DBX, DBY, w, h.
pub type Shown = (u32, u32, u32, u32, u32, u32);

/// Prims of one group of a draw that reads its own target; more overlap in a run than groups allow is drawn as it comes.
const GROUP: usize = 256;
const GROUPS: usize = 96;
/// Prims of shadow volumes looked at together (each is compared with those before it).
const MASKS: u32 = 2048;
/// Fields a frame buffer lives without a draw.
const LIFE: u64 = 240;

/// A picture the game read back (`Op::Keep`): the fine pixels where a target had them, else the memory's.
pub(super) struct Kept {
	pub rect: Rect,
	pub fine: Option<(wgpu::Texture, u32, u32)>,
	pub raw: Vec<u32>,
}

#[derive(Default, Clone, Debug)]
pub struct Counts {
	pub draws: u64,
	pub copies: u64,
	pub tris: u64,
	/// Reads this picture cannot give (mod.rs): 8 / 4 bit or palette out of a drawn frame, a base inside a page, mixed 16 / 32 bit.
	pub odd: u64,
	pub build_ns: u64,
	pub card_ns: u64,
	pub fields: u64,
}

struct Src {
	pic: Pic,
	pal: Option<Pic>,
	/// Index of the target it is, if it is one, and where the texture starts in it.
	of: Option<(usize, i32, i32)>,
}

pub struct Fine {
	pub(super) n: u32,
	card: Card,
	mem: Vec<u8>,
	clut: Box<[[u8; 4]; 512]>,
	pub(super) map: Map,
	pub(super) targets: Vec<Option<Target>>,
	depths: HashMap<(u32, u32, u32), (u64, wgpu::TextureView)>,
	cache: Cache,
	blank: Pic,
	binds: HashMap<(u64, u64, u64), wgpu::BindGroup>,
	pub(super) kept: Vec<Kept>,
	out: Vec<(Arc<wgpu::Texture>, wgpu::TextureView)>,
	steps: Vec<Step>,
	verts: Vec<GV>,
	params: Vec<Params>,
	field: u64,
	pub counts: Counts,
}

fn rows_of(half: bool) -> u32 {
	if half { 64 } else { 32 }
}

impl Fine {
	/// `mem`: the 4 MB local memory with every upload so far applied. `n`: samples per PS2 pixel and direction.
	pub fn new(dev: wgpu::Device, q: wgpu::Queue, kit: Kit, mem: Vec<u8>, n: u32) -> Fine {
		let card = Card::new(dev, q, kit);
		let mut cache = Cache::default();
		let blank = Pic { id: cache.id(), view: make(&card.dev, &card.q, 1, 1, &[vec![255; 4]]), levels: 1, links: 0, low: 0 };
		Fine {
			n,
			card,
			mem,
			clut: Box::new([[0; 4]; 512]),
			map: Map::new(),
			targets: Vec::new(),
			depths: HashMap::new(),
			cache,
			blank,
			binds: HashMap::new(),
			kept: Vec::new(),
			out: Vec::new(),
			steps: Vec::new(),
			verts: Vec::new(),
			params: Vec::new(),
			field: 0,
			counts: Counts::default(),
		}
	}

	pub fn scale(&self) -> u32 {
		self.n
	}

	/// Pipelines made, textures decoded so far, targets alive.
	pub fn sizes(&self) -> (usize, u64, usize) {
		(self.card.made(), self.cache.decoded, self.targets.iter().flatten().count())
	}

	// ---------------- frame buffers ----------------

	fn target(&mut self, fbp: u32, fbw: u32, half: bool, rows: u32) -> usize {
		let fbw = fbw.clamp(1, 32);
		let rows = rows.clamp(1, 1024).next_multiple_of(64);
		if let Some(i) = self.targets.iter().position(|t| t.as_ref().is_some_and(|t| t.fbp == fbp && t.fbw == fbw && t.half == half)) {
			if self.targets[i].as_ref().unwrap().rows < rows {
				self.grow(i, rows);
			}
			self.targets[i].as_mut().unwrap().used = self.field;
			return i;
		}
		// Widths of the shown picture get one size, so that they share their depth buffer.
		let rows = if fbw >= 8 { rows.max(512) } else { rows.max(256) };
		let (tex, view) = self.card.picture("ps2 frame", fbw * 64 * self.n, rows * self.n, COLOUR);
		let t = Target { id: self.cache.id(), fbp, fbw, rows, half, tex, view, under: None, used: self.field, patches: Vec::new(), mine: ([0; 4], 0) };
		match self.targets.iter().position(|t| t.is_none()) {
			Some(i) => {
				self.targets[i] = Some(t);
				i
			}
			None => {
				self.targets.push(Some(t));
				self.targets.len() - 1
			}
		}
	}

	fn grow(&mut self, i: usize, rows: u32) {
		let id = self.cache.id();
		let t = self.targets[i].as_mut().unwrap();
		let (tex, view) = self.card.picture("ps2 frame", t.fbw * 64 * self.n, rows * self.n, COLOUR);
		self.steps.push(Step::Copy { from: t.tex.clone(), at: (0, 0), to: tex.clone(), to_at: (0, 0), size: (t.fbw * 64 * self.n, t.rows * self.n) });
		(t.tex, t.view, t.rows, t.id, t.under) = (tex, view, rows, id, None);
		self.binds.clear(); // they hold the small one
	}

	fn t(&self, i: usize) -> &Target {
		self.targets[i].as_ref().unwrap()
	}

	/// Makes the pages under `r` (target pixels, x1 / y1 outside) this target's: from the frame that holds them now or the PS2 memory.
	fn claim(&mut self, i: usize, r: [u32; 4]) {
		let t = self.t(i);
		let (m, e) = t.mine;
		if e == self.map.epoch && m[0] <= r[0] && m[1] <= r[1] && m[2] >= r[2] && m[3] >= r[3] {
			return;
		}
		let (pr, half, w, rows) = (t.page_rows(), t.half, t.width(), t.rows);
		let (r2, r3) = (r[2].min(w), r[3].min(rows));
		if r[0] >= r2 || r[1] >= r3 {
			return;
		}
		let mut fresh = Vec::new();
		let n = self.n;
		for py in r[1] / pr..r3.div_ceil(pr) {
			for px in r[0] / 64..r2.div_ceil(64) {
				let page = self.t(i).page(px, py);
				let own = self.map.own[page] as usize;
				if own == i + 1 {
					continue;
				}
				let at = (px * 64, py * pr);
				let from = (own > 0).then(|| self.targets[own - 1].as_ref()).flatten().filter(|o| o.half == half).and_then(|o| o.place(page));
				match from {
					Some(p) if own != i + 1 => {
						self.settle(own - 1);
						let (a, b) = (self.t(own - 1).tex.clone(), self.t(i).tex.clone());
						self.steps.push(Step::Copy { from: a, at: (p.0 * n, p.1 * n), to: b, to_at: (at.0 * n, at.1 * n), size: (64 * n, pr * n) });
						self.counts.copies += 1;
					}
					_ => fresh.push(([at.0, at.1, at.0 + 64, at.1 + pr], false)),
				}
				self.map.set(page, i as u16 + 1);
			}
		}
		let epoch = self.map.epoch;
		let t = self.targets[i].as_mut().unwrap();
		t.patches.extend(fresh);
		t.mine = (r, epoch);
	}

	/// Lays the newer parts of the PS2 memory (uploads into a frame) into the target.
	pub(super) fn settle(&mut self, i: usize) {
		let t = self.targets[i].as_mut().unwrap();
		if t.patches.is_empty() {
			return;
		}
		let p = std::mem::take(&mut t.patches);
		let (fbp, fbw, psm) = (t.fbp, t.fbw, if t.half { 2 } else { 0 });
		let r = p.iter().fold([u32::MAX, u32::MAX, 0, 0], |a, (b, _)| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
		let (w, h) = (r[2] - r[0], r[3] - r[1]);
		let l = luts();
		let mut px = Vec::with_capacity((w * h * 4) as usize);
		for y in r[1]..r[3] {
			for x in r[0]..r[2] {
				// SAFETY: `mem` is the whole 4 MB.
				let v = unsafe { rd_px(self.mem.as_ptr(), l, psm, fbp, fbw, x, y) };
				px.extend_from_slice(&crate::gsfull::gs_mem::unpack_col(psm, v, 0x80 << 32));
			}
		}
		let pic = Pic { id: self.cache.id(), view: make(&self.card.dev, &self.card.q, w, h, &[px]), levels: 1, links: 0, low: 0 };
		for rgb in [false, true] {
			let first = self.verts.len() as u32;
			for (b, _) in p.iter().filter(|p| p.1 == rgb) {
				let g = |x: u32, y: u32| GV { p: [x as f32, y as f32, 0.0], stq: [(x - r[0]) as f32 + 0.5, (y - r[1]) as f32 + 0.5, 1.0], c: [128; 4], f: 0.0 };
				self.verts.extend([g(b[0], b[1]), g(b[2], b[1]), g(b[0], b[3]), g(b[2], b[1]), g(b[2], b[3]), g(b[0], b[3])]);
			}
			let n = self.verts.len() as u32 - first;
			if n > 0 {
				let t = self.t(i);
				let pr = Params { size: [t.width() as f32, t.rows as f32], n: self.n as f32, flags: 1 | 4 | 256 | 16384, tsize: [w as f32, h as f32], wrap: 5, tfx: 1, ..Default::default() };
				let key = blend::Key { mix: Mix::Put, mask: if rgb { 7 } else { 15 }, ztst: 1, zwrite: false, cut: false };
				self.put(i, None, key, pr, &pic, None, None, first, n, [0, 0, t.width(), t.rows]);
				// The picture is for this once: kept in the list it stayed on the card (up to 16384 of them, a field's size each).
				self.binds.remove(&(pic.id, self.blank.id, self.blank.id));
			}
		}
	}

	fn depth(&mut self, zbuf: u32, w: u32, h: u32) -> (u64, wgpu::TextureView) {
		if let Some(d) = self.depths.get(&(zbuf, w, h)) {
			return d.clone();
		}
		let (_, v) = self.card.picture("ps2 depth", w, h, DEPTH);
		self.steps.push(Step::Clear { depth: v.clone() });
		let d = (self.cache.id(), v);
		self.depths.insert((zbuf, w, h), d.clone());
		d
	}

	/// The copy a draw reads what lies under it from.
	fn under(&mut self, i: usize) -> (u64, wgpu::Texture, wgpu::TextureView) {
		if self.t(i).under.is_none() {
			let (w, h) = (self.t(i).width() * self.n, self.t(i).rows * self.n);
			let (tex, view) = self.card.picture("ps2 under", w, h, COLOUR);
			let id = self.cache.id();
			self.targets[i].as_mut().unwrap().under = Some((id, tex, view));
		}
		self.t(i).under.clone().unwrap()
	}

	// ---------------- draws ----------------

	/// One draw of vertices `first .. first + n` into target `i` (`z`: the depth buffer it needs, None: any).
	#[allow(clippy::too_many_arguments)]
	fn put(&mut self, i: usize, z: Option<u32>, key: blend::Key, params: Params, tex: &Pic, pal: Option<&Pic>, under: Option<&(u64, wgpu::Texture, wgpu::TextureView)>, first: u32, n: u32, sc: [u32; 4]) {
		let (w, h) = (self.t(i).width() * self.n, self.t(i).rows * self.n);
		let d = self.depth(z.unwrap_or(0), w, h);
		let (id, view) = (self.t(i).id, self.t(i).view.clone());
		if self.params.last() != Some(&params) {
			self.params.push(params);
		}
		let pal = pal.unwrap_or(&self.blank);
		let un = under.map_or((self.blank.id, &self.blank.view), |u| (u.0, &u.2));
		let ids = (tex.id, pal.id, un.0);
		let bind = match self.binds.get(&ids) {
			Some(b) => b.clone(),
			None => {
				let b = self.card.bind([&tex.view, &pal.view, un.1]);
				self.binds.insert(ids, b.clone());
				b
			}
		};
		let k = self.n;
		let sc = [sc[0] * k, sc[1] * k, (sc[2] * k).min(w), (sc[3] * k).min(h)];
		if sc[0] >= sc[2] || sc[1] >= sc[3] {
			return;
		}
		self.steps.push(Step::Pass { id: (id, d.0), colour: view, depth: d.1 });
		self.steps.push(Step::Draw { key, bind, params: self.params.len() as u32 - 1, scissor: [sc[0], sc[1], sc[2] - sc[0], sc[3] - sc[1]], first, n });
		self.counts.draws += 1;
	}

	/// The texture of a run: a frame buffer where the newest pixels at its base were drawn, else decoded from memory.
	fn source(&mut self, cx: &FCtx) -> Src {
		let (psm, tbp, tbw) = (cx.tpsm(), cx.tbp(), cx.tbw());
		let page = tbp as usize / 32 % PAGES;
		let own = self.map.own[page] as usize;
		let high = matches!(psm, 0x1b | 0x24 | 0x2c);
		if own > 0 && !(high && self.map.high[page]) {
			let half = self.t(own - 1).half;
			let fits = match psm {
				0 | 1 | 0x1b | 0x24 | 0x2c => !half,
				2 | 10 => half,
				_ => false,
			};
			if fits && tbp % 32 == 0 {
				let t = self.t(own - 1);
				let at = t.place(page);
				let (tw, th) = cx.tsize();
				let i = match at {
					// The same page order: read in place.
					Some(p) if t.fbw == tbw.max(1) || (tw <= 64 && th <= t.page_rows()) => {
						self.settle(own - 1);
						Some((own - 1, p.0 as i32, p.1 as i32))
					}
					_ => {
						let i = self.target(tbp, tbw, half, th.min(512));
						self.claim(i, [0, 0, tw.min(tbw.max(1) * 64), th.min(512)]);
						self.settle(i);
						Some((i, 0, 0))
					}
				};
				if let Some((i, x, y)) = i {
					let t = self.targets[i].as_mut().unwrap();
					t.used = self.field;
					let pic = Pic { id: t.id, view: t.view.clone(), levels: 1, links: 0, low: 0 };
					let pal = high.then(|| self.cache.palette(&self.card.dev, &self.card.q, self.field, &self.clut));
					return Src { pic, pal, of: Some((i, x, y)) };
				}
			}
			self.counts.odd += 1;
		}
		let map = &self.map;
		let pic = self.cache.get(&self.card.dev, &self.card.q, self.field, &self.mem, &self.clut, cx, |lo, hi| map.newest(lo, hi));
		Src { pic, pal: None, of: None }
	}

	fn params(&self, cx: &FCtx, i: usize, src: Option<&Src>) -> Params {
		let t = self.t(i);
		let on = |c: bool, b: u32| if c { b } else { 0 };
		let mmin = (cx.tex1 >> 6 & 7) as u32;
		let c = cx.clamp;
		let mut p = Params { size: [t.width() as f32, t.rows as f32], n: self.n as f32, ..Default::default() };
		p.flags = on(cx.tme(), 1) | on(cx.fge(), 2) | on(cx.tex0 >> 34 & 1 != 0, 4) | on(cx.bits & 2 != 0, 8) | on(cx.bits & 1 != 0, 16)
			| on(matches!(cx.fpsm, 2 | 10), 32) | on(cx.fpsm == 1, 64) | on(cx.tex1 & 0x20 != 0, 256) | on(matches!(mmin, 1 | 4 | 5), 512)
			| on(cx.abe(), 1024) | on(cx.test >> 14 & 1 != 0, 2048) | on(cx.test >> 15 & 1 != 0, 4096) | on(cx.bits & 4 != 0, 8192);
		let f = |k: u32| (cx.fogcol >> k & 255) as f32;
		p.fog = [f(0), f(8), f(16)];
		p.test = (cx.test >> 1 & 7) as u32 | ((cx.test >> 4 & 255) as u32) << 8;
		p.blend = (cx.alpha & 255) as u32 | ((cx.alpha >> 32 & 255) as u32) << 8;
		p.mask = cx.fbmsk;
		let Some(s) = src else { return p };
		let (tw, th) = cx.tsize();
		p.tsize = [tw as f32, th as f32];
		p.wrap = (c & 15) as u32;
		p.region = [(c >> 4 & 0x3ff) as i32, (c >> 14 & 0x3ff) as i32, (c >> 24 & 0x3ff) as i32, (c >> 34 & 0x3ff) as i32];
		p.tfx = (cx.tex0 >> 35 & 3) as u32;
		p.lod = [((cx.tex1 >> 32 & 0xfff) as i32) << 20 >> 20, 0].map(|k| k as f32 / 16.0);
		p.lod[1] = if cx.tex1 & 1 != 0 { 0.0 } else { (1u32 << (cx.tex1 >> 19 & 3)) as f32 };
		p.mip = (s.pic.levels - 1).min((cx.tex1 >> 2 & 7) as u32) | mmin << 4 | s.pic.links << 8;
		if let Some((_, x, y)) = s.of {
			p.off = [x, y];
			p.mip = 0;
			p.kind = match cx.tpsm() {
				0x1b => 2 | 255 << 12,
				0x24 => 2 | 15 << 12,
				0x2c => 2 | 4 << 8 | 15 << 12,
				_ => 1,
			};
			p.clut = if cx.tpsm() == 0x1b { 0 } else { cx.clut_off };
			let fmt = match cx.tpsm() {
				1 => 1,
				2 | 10 => 2,
				_ => 0,
			};
			p.texa = (cx.texa & 255) as u32 | ((cx.texa >> 32 & 255) as u32) << 8 | ((cx.texa >> 15 & 1) as u32) << 16 | fmt << 24;
		}
		p
	}

	fn run(&mut self, cx: &FCtx, prims: &[(u32, [FVtx; 3])]) {
		let mut passes = blend::passes(cx);
		if passes.is_empty() || !matches!(cx.fpsm, 0 | 1 | 2 | 10) || cx.fbw == 0 {
			return;
		}
		let boxes: Vec<Option<Box16>> = prims.iter().map(|p| shape::bounds(cx, p.0, &p.1)).collect();
		let Some(all) = boxes.iter().flatten().copied().reduce(shape::join) else { return };
		// 16-bit frames of their own are kept apart; a frame used in both depths of colour is the newest kind's.
		let half = matches!(cx.fpsm, 2 | 10);
		let i = self.target(cx.fbp, cx.fbw, half, (all[3] as u32).div_ceil(16).max(cx.sc[3] as u32 + 1).min(1024));
		let px = |b: &Box16| [b[0] as u32 / 16, b[1] as u32 / 16, (b[2] as u32).div_ceil(16), (b[3] as u32).div_ceil(16)];
		self.claim(i, px(&all));
		self.settle(i);
		let src = cx.tme().then(|| self.source(cx));
		if cx.fpsm == 0 && cx.fbmsk >> 24 != 0xff {
			self.lower(i, px(&all));
		}
		if passes.len() > 1 && solid(cx, src.as_ref().map(|s| &s.pic), prims) {
			passes = blend::passes(&FCtx { test: cx.test & !1, ..*cx });
		}
		if !self.card.kit.dual {
			for p in &mut passes {
				if !matches!(p.key.mix, Mix::Put | Mix::Shader) {
					(p.key.mix, p.key.cut) = (Mix::Shader, true);
				}
			}
		}
		let own = src.as_ref().and_then(|s| s.of).filter(|o| o.0 == i);
		let reads = own.is_some() || passes.iter().any(|p| p.key.mix == Mix::Shader);
		let mut base = self.params(cx, i, src.as_ref());
		if let Some(d) = src.as_ref().filter(|s| s.of.is_some()).and_then(|_| shape::same_place(cx, prims)) {
			(base.flags, base.snap) = (base.flags | 32768, d);
		} else if src.as_ref().is_some_and(|s| s.of.is_some()) && (cx.fbw < 8 || cx.tbw() < 8) {
			// The chain of small frames that makes a glow blurs by filtering between whole PS2 pixels; between samples a quarter as wide
			// it left the picture as a grid of copies [C: R&C3 saves 0002, 0047: 512 -> 256 -> 128 -> 64 and back, texel = position].
			base.flags |= 65536;
		}
		let whole = src.as_ref().is_some_and(|s| s.of.is_some()) && cx.tex1 & 0x20 == 0;
		if !reads {
			let first = self.verts.len() as u32;
			for (p, _) in prims.iter().zip(&boxes).filter(|p| p.1.is_some()) {
				shape::build(cx, p.0, &p.1, whole, &mut self.verts);
			}
			let n = self.verts.len() as u32 - first;
			return self.group(cx, i, &passes, base, src.as_ref(), None, first, n);
		}
		// Groups whose prims do not cover each other: each reads the picture as the group found it.
		let mut from = 0;
		let mut groups = 0;
		while from < prims.len() {
			let mut dst: Option<Box16> = None;
			let mut rd: Option<Box16> = None;
			let mut to = from;
			while to < prims.len() && (to - from < GROUP || groups >= GROUPS) {
				if let Some(b) = &boxes[to] {
					let r = own.map(|(_, x, y)| {
						let r = shape::reads(cx, prims[to].0, &prims[to].1);
						[r[0] + x * 16 - 16, r[1] + y * 16 - 16, r[2] + x * 16 + 16, r[3] + y * 16 + 16]
					});
					if groups < GROUPS && dst.is_some_and(|d| shape::meet(&d, b) || r.is_some_and(|r| shape::meet(&d, &inner(r)))) {
						let clash = (from..to).any(|k| boxes[k].is_some_and(|o| (shape::meet(&o, b) && shape::cover(cx, &prims[k], &prims[to])) || r.is_some_and(|r| shape::meet(&o, &inner(r)))));
						if clash {
							break;
						}
					}
					dst = Some(dst.map_or(*b, |d| shape::join(d, *b)));
					rd = match (rd, r) {
						(Some(a), Some(b)) => Some(shape::join(a, b)),
						(a, b) => a.or(b),
					};
				}
				to += 1;
			}
			let to = to.max(from + 1);
			groups += 1;
			if let Some(d) = dst {
				let u = self.under(i);
				let k = self.n;
				let t = self.t(i);
				let (w, h) = (t.width(), t.rows);
				let area = rd.map_or(d, |r| shape::join(d, r));
				let a = [(area[0].max(0) as u32 / 16).min(w), (area[1].max(0) as u32 / 16).min(h), (area[2].max(0) as u32).div_ceil(16).min(w), (area[3].max(0) as u32).div_ceil(16).min(h)];
				if a[0] < a[2] && a[1] < a[3] {
					let from = t.tex.clone();
					self.steps.push(Step::Copy { from, at: (a[0] * k, a[1] * k), to: u.1.clone(), to_at: (a[0] * k, a[1] * k), size: ((a[2] - a[0]) * k, (a[3] - a[1]) * k) });
					self.counts.copies += 1;
				}
				let first = self.verts.len() as u32;
				for k in from..to {
					if boxes[k].is_some() {
						shape::build(cx, prims[k].0, &prims[k].1, whole, &mut self.verts);
					}
				}
				let n = self.verts.len() as u32 - first;
				let s = own.map(|o| Src { pic: Pic { id: u.0, view: u.2.clone(), levels: 1, links: 0, low: 0 }, pal: src.as_ref().and_then(|s| s.pal.clone()), of: Some(o) });
				self.group(cx, i, &passes, base, s.as_ref().or(src.as_ref()), Some(&u), first, n);
			}
			from = to;
		}
	}

	/// Shadow volumes: hundreds of small strips one after the other that multiply the frame's own alpha, each pixel by itself. Drawn run by
	/// run they made a copy of the frame and a pass for nearly every triangle (600 a field [C: R&C3 saves 0002, 0023, 0047]); taken together
	/// only what truly covers each other needs a round of its own. How many ops from `at` on were drawn (0: not such a stretch).
	fn masks(&mut self, s: &Stream, at: usize) -> usize {
		let Op::Draw { ctx, first: start, .. } = s.ops[at] else { return 0 };
		let cx = &s.ctxs[ctx as usize];
		let of_itself = cx.tme() && cx.fpsm == 0 && cx.fbw != 0 && cx.fbmsk == 0xff_ffff && (cx.tex0 & 0x3fff) as u32 == cx.fbp && cx.tpsm() == 0;
		if !of_itself || crate::devtune::f32("ps2_masks", 1.0) < 0.5 {
			return 0;
		}
		let same = |o: &FCtx| FCtx { at: o.at & !7, ..*o } == FCtx { at: cx.at & !7, ..*cx };
		let mut parts: Vec<std::ops::Range<usize>> = Vec::new();
		let mut end = start;
		for o in &s.ops[at..] {
			let Op::Draw { ctx, first, n } = *o else { break };
			if first != end || first + n - start > MASKS || !same(&s.ctxs[ctx as usize]) {
				break;
			}
			end = first + n;
			parts.push((first - start) as usize..(end - start) as usize);
		}
		if !parts.is_empty() && self.mask_rounds(cx, &s.prims[start as usize..end as usize], &parts) { parts.len() } else { 0 }
	}

	fn mask_rounds(&mut self, cx: &FCtx, prims: &[(u32, [FVtx; 3])], parts: &[std::ops::Range<usize>]) -> bool {
		let passes = blend::passes(cx);
		let Some(place) = shape::same_place(cx, prims).filter(|_| passes.len() == 1 && passes[0].key.mix == Mix::Put && passes[0].key.mask == 8) else { return false };
		let boxes: Vec<Option<Box16>> = prims.iter().map(|p| shape::bounds(cx, p.0, &p.1)).collect();
		let around = |b: &[Option<Box16>]| b.iter().flatten().copied().reduce(shape::join);
		let Some(all) = around(&boxes) else { return true };
		let i = self.target(cx.fbp, cx.fbw, false, (all[3] as u32).div_ceil(16).max(cx.sc[3] as u32 + 1).min(1024));
		let px = |b: &Box16| [b[0] as u32 / 16, b[1] as u32 / 16, (b[2] as u32).div_ceil(16), (b[3] as u32).div_ceil(16)];
		let areas: Vec<[u32; 4]> = parts.iter().filter_map(|p| around(&boxes[p.clone()])).map(|b| px(&b)).collect();
		areas.iter().for_each(|&a| self.claim(i, a));
		self.settle(i);
		let src = self.source(cx);
		let Some(own) = src.of.filter(|o| o.0 == i) else { return false };
		areas.iter().for_each(|&a| self.lower(i, a));
		let mut base = self.params(cx, i, Some(&src));
		(base.flags, base.snap) = (base.flags | 32768, place);
		let rounds = shape::rounds(cx, prims, &boxes);
		for r in 0..=rounds.iter().copied().max().unwrap_or(0) {
			let mine = || (0..prims.len()).filter(|&k| rounds[k] == r && boxes[k].is_some());
			let Some(d) = mine().filter_map(|k| boxes[k]).reduce(shape::join) else { continue };
			let u = self.under(i);
			let (k, t) = (self.n, self.t(i));
			let a = px(&d);
			let a = [a[0], a[1], a[2].min(t.width()), a[3].min(t.rows)];
			if a[0] >= a[2] || a[1] >= a[3] {
				continue;
			}
			let from = t.tex.clone();
			self.steps.push(Step::Copy { from, at: (a[0] * k, a[1] * k), to: u.1.clone(), to_at: (a[0] * k, a[1] * k), size: ((a[2] - a[0]) * k, (a[3] - a[1]) * k) });
			self.counts.copies += 1;
			let first = self.verts.len() as u32;
			for k in mine() {
				shape::build(cx, prims[k].0, &prims[k].1, cx.tex1 & 0x20 == 0, &mut self.verts);
			}
			let n = self.verts.len() as u32 - first;
			let s = Src { pic: Pic { id: u.0, view: u.2.clone(), levels: 1, links: 0, low: 0 }, pal: None, of: Some(own) };
			self.group(cx, i, &passes, base, Some(&s), None, first, n);
		}
		true
	}

	/// The passes of one stretch of vertices.
	#[allow(clippy::too_many_arguments)]
	fn group(&mut self, cx: &FCtx, i: usize, passes: &[Pass], base: Params, src: Option<&Src>, under: Option<&(u64, wgpu::Texture, wgpu::TextureView)>, first: u32, n: u32) {
		if n == 0 {
			return;
		}
		self.counts.tris += n as u64 / 3;
		let blank = self.blank.clone();
		let sc = [cx.sc[0].max(0) as u32, cx.sc[2].max(0) as u32, cx.sc[1].max(-1) as u32 + 1, cx.sc[3].max(-1) as u32 + 1];
		for p in passes {
			let mut pr = base;
			pr.test |= if p.pick == ALL { 0 } else { p.pick << 16 };
			let needs = p.key.zwrite || p.key.ztst > 1;
			let un = under.filter(|_| p.key.mix == Mix::Shader);
			self.put(i, needs.then_some(cx.zbuf), p.key, pr, src.map_or(&blank, |s| &s.pic), src.and_then(|s| s.pal.as_ref()), un, first, n, sc);
		}
	}

	/// Draws that write alpha take the frame's upper byte back from what was uploaded there.
	fn lower(&mut self, i: usize, r: [u32; 4]) {
		let t = self.targets[i].as_ref().unwrap();
		for py in r[1] / t.page_rows()..r[3].min(t.rows).div_ceil(t.page_rows()) {
			for px in r[0] / 64..r[2].min(t.width()).div_ceil(64) {
				self.map.high[t.page(px, py)] = false;
			}
		}
	}

	// ---------------- memory ----------------

	/// Rectangle `r` of the PS2 memory has new contents.
	fn wrote(&mut self, r: Rect) {
		let [bp, bw, psm, x, y, w, h] = r;
		if w == 0 || h == 0 {
			return;
		}
		self.map.count += 1;
		let count = self.map.count;
		let (lo, hi) = span(psm, bp, bw, x, y, w, h);
		let high = matches!(psm, 0x1b | 0x24 | 0x2c);
		for page in lo as usize / 32..(hi as usize).div_ceil(32).min(PAGES) {
			self.map.up[page] = count;
			if high {
				self.map.high[page] = true;
				continue;
			}
			let own = self.map.own[page] as usize;
			if own == 0 {
				self.map.high[page] = true;
				continue;
			}
			let half = self.t(own - 1).half;
			let same = match psm {
				0 | 1 => !half,
				2 | 10 => half,
				_ => false,
			};
			let at = self.t(own - 1).place(page).filter(|_| same && bp % 32 == 0);
			let Some((tx, ty)) = at else {
				self.map.set(page, 0);
				self.map.high[page] = true;
				continue;
			};
			// The part of the rectangle on this page.
			let (pr, bw) = (rows_of(half), bw.max(1));
			let Some(d) = (page as u32).checked_sub(bp / 32) else { continue };
			let (sx, sy) = (d % bw * 64, d / bw * pr);
			let (x0, y0, x1, y1) = (x.max(sx), y.max(sy), (x + w).min(sx + 64), (y + h).min(sy + pr));
			if x0 < x1 && y0 < y1 {
				let b = [tx + x0 - sx, ty + y0 - sy, tx + x1 - sx, ty + y1 - sy];
				self.targets[own - 1].as_mut().unwrap().patches.push((b, psm == 1));
			}
		}
	}

	/// The frame that holds rectangle `r` whole, and where: its first page is a target's and the rows follow as in the target.
	fn holder(&self, r: &Rect) -> Option<(usize, u32, u32)> {
		let [bp, bw, psm, x, y, w, h] = *r;
		let half = matches!(psm, 2 | 10);
		if !matches!(psm, 0 | 1 | 2 | 10) || bp % 32 != 0 {
			return None;
		}
		let pr = rows_of(half);
		let bw = bw.max(1);
		let page = ((bp / 32 + y / pr * bw + x / 64) as usize) % PAGES;
		let own = self.map.own[page] as usize;
		let t = self.targets.get(own.checked_sub(1)?)?.as_ref().filter(|t| t.half == half)?;
		let p = t.place(page)?;
		let one = x % 64 + w <= 64 && y % pr + h <= pr;
		(one || t.fbw == bw).then_some((own - 1, p.0 + x % 64, p.1 + y % pr))
	}

	/// The rectangle cut at the page borders.
	pub(super) fn tiles(r: &Rect) -> Vec<Rect> {
		let [bp, bw, psm, x, y, w, h] = *r;
		let pr = rows_of(matches!(psm, 2 | 10));
		let mut v = Vec::new();
		let mut ty = y;
		while ty < y + h {
			let th = (pr - ty % pr).min(y + h - ty);
			let mut tx = x;
			while tx < x + w {
				let tw = (64 - tx % 64).min(x + w - tx);
				v.push([bp, bw, psm, tx, ty, tw, th]);
				tx += tw;
			}
			ty += th;
		}
		v
	}

	fn raw(&self, r: &Rect) -> Vec<u32> {
		let [bp, bw, psm, x, y, w, h] = *r;
		let l = luts();
		// SAFETY: `mem` is the whole 4 MB.
		(y..y + h).flat_map(|yy| (x..x + w).map(move |xx| (xx, yy))).map(|(xx, yy)| unsafe { rd_px(self.mem.as_ptr(), l, psm, bp, bw, xx, yy) }).collect()
	}

	fn keep(&mut self, r: Rect) {
		if r[5] == 0 || r[6] == 0 || r[5] * r[6] > 1 << 20 {
			return;
		}
		for t in Self::tiles(&r) {
			self.kept.retain(|k| k.rect != t);
			let (n, w, h) = (self.n, t[5], t[6]);
			let fine = self.holder(&t).map(|(i, x, y)| {
				self.settle(i);
				let (tex, _) = self.card.picture("ps2 kept", w * n, h * n, COLOUR);
				self.steps.push(Step::Copy { from: self.t(i).tex.clone(), at: (x * n, y * n), to: tex.clone(), to_at: (0, 0), size: (w * n, h * n) });
				(tex, self.t(i).fbp, self.t(i).fbw)
			});
			let raw = if fine.is_none() { self.raw(&t) } else { Vec::new() };
			self.kept.push(Kept { rect: t, fine, raw });
		}
		if self.kept.len() > 1024 {
			let n = self.kept.len() - 1024;
			self.kept.drain(..n);
		}
	}

	fn back(&mut self, r: Rect) {
		for t in Self::tiles(&r) {
			let Some(k) = self.kept.iter().position(|k| k.rect == t) else { continue };
			let (n, w, h) = (self.n, t[5], t[6]);
			let Some((tex, fbp, fbw)) = self.kept[k].fine.clone() else {
				let l = luts();
				for (j, v) in self.kept[k].raw.iter().enumerate() {
					// SAFETY: `mem` is the whole 4 MB.
					unsafe { wr_px(self.mem.as_mut_ptr(), l, t[2], t[0], t[1], t[3] + j as u32 % w, t[4] + j as u32 / w, *v) };
				}
				self.wrote(t);
				continue;
			};
			if self.holder(&t).is_none() {
				let half = matches!(t[2], 2 | 10);
				let i = self.target(fbp, fbw, half, 512);
				let page = ((t[0] / 32 + t[4] / rows_of(half) * t[1].max(1) + t[3] / 64) as usize) % PAGES;
				let Some(p) = self.t(i).place(page) else { continue };
				self.claim(i, [p.0, p.1, p.0 + 64, p.1 + rows_of(half)]);
			}
			let Some((i, x, y)) = self.holder(&t) else { continue };
			self.settle(i);
			self.steps.push(Step::Copy { from: tex, at: (0, 0), to: self.t(i).tex.clone(), to_at: (x * n, y * n), size: (w * n, h * n) });
		}
	}

	fn copy(&mut self, bb: u64, pos: u64, rr: u64) {
		let f = |w: u64, s: u32, m: u64| (w >> s & m) as u32;
		let (w, h) = (f(rr, 0, 0xfff), f(rr, 32, 0xfff));
		let s: Rect = [f(bb, 0, 0x3fff), f(bb, 16, 63), f(bb, 24, 63), f(pos, 0, 0x7ff), f(pos, 16, 0x7ff), w, h];
		let d: Rect = [f(bb, 32, 0x3fff), f(bb, 48, 63), f(bb, 56, 63), f(pos, 32, 0x7ff), f(pos, 48, 0x7ff), w, h];
		if w == 0 || h == 0 {
			return;
		}
		if let Some((i, x, y)) = self.holder(&s).filter(|_| d[0] % 32 == 0 && matches!(d[2], 2 | 10) == matches!(s[2], 2 | 10) && matches!(d[2], 0 | 1 | 2 | 10)) {
			self.settle(i);
			let n = self.n;
			let j = self.target(d[0], d[1], matches!(d[2], 2 | 10), d[4] + h);
			self.claim(j, [d[3], d[4], d[3] + w, d[4] + h]);
			if d[2] == 0 {
				self.lower(j, [d[3], d[4], d[3] + w, d[4] + h]);
			}
			self.settle(j);
			let (sw, sh) = ((w).min(self.t(i).width().saturating_sub(x)).min(self.t(j).width().saturating_sub(d[3])), h.min(self.t(i).rows.saturating_sub(y)).min(self.t(j).rows.saturating_sub(d[4])));
			if sw == 0 || sh == 0 {
				return;
			}
			let mut from = (self.t(i).tex.clone(), (x * n, y * n));
			if i == j {
				let u = self.under(i);
				self.steps.push(Step::Copy { from: from.0, at: from.1, to: u.1.clone(), to_at: from.1, size: (sw * n, sh * n) });
				from.0 = u.1;
			}
			self.steps.push(Step::Copy { from: from.0, at: from.1, to: self.t(j).tex.clone(), to_at: (d[3] * n, d[4] * n), size: (sw * n, sh * n) });
			self.counts.copies += 1;
			return;
		}
		// SAFETY: `mem` is the whole 4 MB.
		unsafe { local_copy(self.mem.as_mut_ptr(), bb, pos, rr) };
		self.wrote(d);
	}

	fn upload(&mut self, bb: u64, pos: u64, rr: u64, at: (u32, u32), data: &[u128]) {
		let f = |w: u64, s: u32, m: u64| (w >> s & m) as u32;
		let mut t = Trx { x: at.0, y: at.1 };
		// SAFETY: `mem` is the whole 4 MB.
		unsafe { put_run(self.mem.as_mut_ptr(), bb, pos, rr, &mut t, data) };
		let (w, h) = (f(rr, 0, 0xfff), f(rr, 32, 0xfff));
		let end = if t.x > 0 { t.y + 1 } else { t.y }.min(h).max(at.1 + 1);
		self.wrote([f(bb, 32, 0x3fff), f(bb, 48, 63), f(bb, 56, 63), f(pos, 32, 0x7ff), f(pos, 48, 0x7ff) + at.1, w, end - at.1]);
	}

	// ---------------- a field ----------------

	/// The finished picture: the shown buffer as a texture of its own.
	fn show(&mut self, s: Shown) -> FinePic {
		let (fbp, fbw, dbx, dby, w, h) = s;
		let (w, h) = (w.clamp(1, 1024), h.clamp(1, 1024));
		let own = self.map.own[fbp as usize / 32 % PAGES] as usize;
		let i = match own {
			o if o > 0 && self.t(o - 1).fbp == fbp && self.t(o - 1).fbw == fbw => o - 1,
			_ => {
				let half = own > 0 && self.t(own - 1).half;
				let i = self.target(fbp, fbw, half, dby + h);
				self.claim(i, [dbx, dby, dbx + w, dby + h]);
				i
			}
		};
		self.settle(i);
		self.targets[i].as_mut().unwrap().used = self.field;
		let n = self.n;
		let (ow, oh) = (w * n, h * n);
		self.out.retain(|o| (o.0.width(), o.0.height()) == (ow, oh));
		let k = match self.out.iter().position(|o| Arc::strong_count(&o.0) == 1) {
			Some(k) if self.out.len() > 2 => k,
			_ => {
				let (t, v) = self.card.picture("ps2 picture", ow, oh, COLOUR);
				self.out.push((Arc::new(t), v));
				self.out.len() - 1
			}
		};
		let o = self.out.remove(k); // the newest lies last
		let (tex, view) = (o.0.clone(), o.1.clone());
		self.out.push(o);
		let first = self.verts.len() as u32;
		let g = |x: u32, y: u32| GV { p: [x as f32, y as f32, 0.0], stq: [(x + dbx) as f32 + 0.5, (y + dby) as f32 + 0.5, 1.0], c: [128; 4], f: 0.0 };
		self.verts.extend([g(0, 0), g(w, 0), g(0, h), g(w, 0), g(w, h), g(0, h)]);
		let t = self.t(i);
		let pic = Pic { id: t.id, view: t.view.clone(), levels: 1, links: 0, low: 0 };
		let params = Params { size: [w as f32, h as f32], n: n as f32, flags: 1 | 4 | 128 | 256, tsize: [t.width() as f32, t.rows as f32], kind: 1, wrap: 5, tfx: 1, ..Default::default() };
		self.params.push(params);
		let bind = self.card.bind([&pic.view, &self.blank.view, &self.blank.view]);
		self.depths.retain(|k, _| k.0 != u32::MAX || (k.1, k.2) == (ow, oh));
		let d = self.depth(u32::MAX, ow, oh);
		let id = self.cache.id();
		self.steps.push(Step::Pass { id: (id, d.0), colour: view, depth: d.1 });
		let key = blend::Key { mix: Mix::Put, mask: 15, ztst: 1, zwrite: false, cut: false };
		self.steps.push(Step::Draw { key, bind, params: self.params.len() as u32 - 1, scissor: [0, 0, ow, oh], first, n: 6 });
		FinePic { tex, w: ow, h: oh }
	}

	/// Draws one field; `shown`: what the TV shows after it. The commands are ready to submit (before the picture is used).
	pub fn field(&mut self, s: &Stream, shown: Option<Shown>) -> (Option<FinePic>, Vec<wgpu::CommandBuffer>) {
		self.begin(s.ops.len());
		self.part(s);
		self.finish(shown)
	}

	/// A field of about `ops` ops begins; its stream may come in parts (side.rs).
	pub(super) fn begin(&mut self, ops: usize) {
		self.field += 1;
		self.card.room((ops + 64) * 4);
		if self.card.ub_new || self.binds.len() > 16384 || self.cache.sweep(self.field) {
			self.binds.clear();
			self.card.ub_new = false;
		}
		self.expire();
	}

	pub(super) fn part(&mut self, s: &Stream) {
		let t0 = std::time::Instant::now();
		let mut next = 0;
		while let Some(o) = s.ops.get(next) {
			next += 1;
			match o {
				Op::Upload { bb, pos, rr, at, data } => self.upload(*bb, *pos, *rr, *at, data),
				Op::Copy { bb, pos, rr } => self.copy(*bb, *pos, *rr),
				Op::Clut { cbp, cfmt, t4, off, texa } => {
					if self.map.own[*cbp as usize / 32 % PAGES] > 0 {
						self.counts.odd += 1;
					}
					// SAFETY: `mem` is the whole 4 MB.
					unsafe { clut_read(self.mem.as_ptr(), &mut self.clut, *cbp, *cfmt, *t4, *off as usize, *texa) };
				}
				Op::Draw { ctx, first, n } => {
					let more = self.masks(s, next - 1);
					if more == 0 {
						self.run(&s.ctxs[*ctx as usize], &s.prims[*first as usize..(*first + *n) as usize]);
					}
					next += more.max(1) - 1;
				}
				Op::Keep(r) => self.keep(*r),
				Op::Back(r) => self.back(*r),
			}
		}
		self.counts.build_ns += t0.elapsed().as_nanos() as u64;
	}

	pub(super) fn finish(&mut self, shown: Option<Shown>) -> (Option<FinePic>, Vec<wgpu::CommandBuffer>) {
		let pic = shown.map(|s| self.show(s));
		let t1 = std::time::Instant::now();
		// More blocks than the guess (groups): the bind groups name the old buffer, so the field is cut there.
		let most = (self.card.ub.size() / 256) as usize;
		if self.params.len() > most {
			eprintln!("ps2 fine: {} parameter blocks, room for {most}: the rest of the field is left out", self.params.len());
			self.steps.retain(|s| !matches!(s, Step::Draw { params, .. } if *params as usize >= most));
			self.params.truncate(most);
		}
		let c = self.flush();
		self.counts.card_ns += t1.elapsed().as_nanos() as u64;
		self.counts.fields += 1;
		(pic, c)
	}

	/// The steps so far as commands.
	pub(super) fn flush(&mut self) -> Vec<wgpu::CommandBuffer> {
		let c = self.card.run(&self.steps, &self.verts, &self.params);
		self.steps.clear();
		self.verts.clear();
		self.params.clear();
		c
	}

	/// Lets go of frame buffers nobody drew for a while.
	fn expire(&mut self) {
		let mut gone = false;
		for i in 0..self.targets.len() {
			if self.targets[i].as_ref().is_some_and(|t| t.used + LIFE < self.field) {
				self.targets[i] = None;
				(0..PAGES).filter(|&p| self.map.own[p] as usize == i + 1).collect::<Vec<_>>().into_iter().for_each(|p| self.map.set(p, 0));
				gone = true;
			}
		}
		if gone {
			let live: Vec<(u32, u32)> = self.targets.iter().flatten().map(|t| (t.width() * self.n, t.rows * self.n)).collect();
			self.depths.retain(|k, _| k.0 == u32::MAX || live.contains(&(k.1, k.2)));
			self.binds.clear();
		}
	}
}

/// No pixel of these prims can fail the alpha test (most of a world: opaque textures drawn with a test for >= AREF): one pass does.
fn solid(cx: &FCtx, pic: Option<&Pic>, prims: &[(u32, [FVtx; 3])]) -> bool {
	let least = match cx.test >> 1 & 7 {
		5 => (cx.test >> 4 & 255) as u32,
		6 => (cx.test >> 4 & 255) as u32 + 1,
		_ => return false,
	};
	let of = |v: &[FVtx; 3], n: usize| v[..n].iter().map(|v| v.rgba[3]).min().unwrap_or(0) as u32;
	let drawn = || prims.iter().map(|(ty, v)| of(v, if *ty == 0 { 1 } else if matches!(ty, 1 | 2 | 6) { 2 } else { 3 })).min().unwrap_or(0);
	let texel = pic.map_or(0, |p| p.low as u32);
	let a = match (pic.is_some() && cx.tex0 >> 34 & 1 != 0, cx.tex0 >> 35 & 3) {
		(false, _) => drawn(),
		(true, 0) if texel == 0 => 0,
		(true, 0) => texel * drawn() / 128,
		(true, 1 | 3) => texel,
		(true, _) => texel + drawn(),
	};
	a >= least
}

/// A read box without its margin: prims that read right beside what another wrote (strips of a full-screen pass) do not clash.
fn inner(r: Box16) -> Box16 {
	[r[0] + 40, r[1] + 40, r[2] - 40, r[3] - 40]
}

