//! Textures out of local memory: decoded once per content (the games send most of their pictures again every field).
use super::stream::FCtx;
use crate::gsfull::gs_mem::{luts, rd_px, span, unpack_col};
use std::collections::HashMap;
use xxhash_rust::xxh3::{xxh3_64, xxh3_64_with_seed};

/// A picture on the card.
#[derive(Clone)]
pub struct Pic {
	pub id: u64,
	pub view: wgpu::TextureView,
	pub levels: u32,
	/// Bit n: level n shows the same picture as level n + 1 (`links`), so a finer picture may take it where the PS2 took the next one.
	pub links: u32,
	/// Its smallest alpha (0: not known).
	pub low: u8,
}

struct Slot {
	pic: Pic,
	used: u64,
}

/// What of the registers decides the decoded picture.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Name {
	tex0: u64,
	mips: [u64; 3],
	size: (u32, u32),
	texa: u64,
	pal: u64,
}

#[derive(Default)]
pub struct Cache {
	/// Name -> (content, the upload count when it was read).
	names: HashMap<Name, (u64, u64, u64)>,
	pics: HashMap<u64, Slot>,
	next: u64,
	pub decoded: u64,
}


/// Base and width of mip level `n` (MIPTBP words, or packed behind level 0 with MTBA).
fn level_base(cx: &FCtx, n: u32) -> (u32, u32) {
	if cx.tex1 & 0x200 != 0 {
		let bits = match cx.tpsm() {
			0x01 => 24,
			0x02 | 0x0a => 16,
			0x13 => 8,
			0x14 => 4,
			_ => 32,
		};
		let ((tw, th), mut bp, mut bw) = (cx.tsize(), cx.tbp(), cx.tbw());
		for k in 0..n {
			bp += ((tw >> k).max(1) * (th >> k).max(1) * bits / 8).div_ceil(256);
			bw = (bw / 2).max(1);
		}
		return (bp, bw);
	}
	let w = if n <= 3 { cx.mip1 >> (20 * (n - 1)) } else { cx.mip2 >> (20 * (n - 4)) };
	((w & 0x3fff) as u32, (w >> 14 & 0x3f) as u32)
}

/// Texels the wrap modes can reach.
fn extent(cx: &FCtx) -> (u32, u32) {
	let (tw, th) = cx.tsize();
	let c = cx.clamp;
	let e = |m: u64, size: u32, lo: u32, hi: u32| match m & 3 {
		2 => size.max(hi + 1),
		3 => size.max((lo | hi) + 1),
		_ => size,
	};
	(e(c, tw, (c >> 4 & 0x3ff) as u32, (c >> 14 & 0x3ff) as u32), e(c >> 2, th, (c >> 24 & 0x3ff) as u32, (c >> 34 & 0x3ff) as u32))
}

fn decode(m: &[u8], cx: &FCtx, clut: &[[u8; 4]; 512], bp: u32, bw: u32, w: u32, h: u32) -> Vec<u8> {
	let (l, p, psm) = (luts(), m.as_ptr(), cx.tpsm());
	let mut out = Vec::with_capacity((w * h * 4) as usize);
	for y in 0..h {
		for x in 0..w {
			// SAFETY: `m` is the whole 4 MB; every address is cut to it (gs_mem).
			let raw = unsafe { rd_px(p, l, psm, bp, bw, x, y) };
			out.extend_from_slice(&match psm {
				0x13 | 0x1b => clut[raw as usize & 0xff],
				0x14 | 0x24 | 0x2c => clut[(raw as usize & 15) + cx.clut_off as usize & 511],
				_ => unpack_col(psm, raw, cx.texa),
			});
		}
	}
	out
}

/// Which levels hold the picture of the level after them. The games send only the levels the PS2 looks at: at a finer level's address
/// lie often another texture's texels [C: R&C3 save 0023, 0x3396: level 0 of a 128 x 128 picture holds a 32 x 32 one], and a finer
/// picture must not take those. Halved, a true level looks like the next one; a foreign one does not.
fn links(v: &[Vec<u8>], w: u32, h: u32) -> u32 {
	let mut out = 0;
	for n in 0..v.len().saturating_sub(1) {
		let size = |k: usize| ((w >> k).max(1) as usize, (h >> k).max(1) as usize);
		let ((fw, fh), (cw, ch)) = (size(n), size(n + 1));
		let (mut off, mut sum, mut sq) = (0f64, [0f64; 4], [0f64; 4]);
		for y in 0..ch {
			for x in 0..cw {
				for c in 0..4 {
					let f = |dx: usize, dy: usize| v[n][((y * 2 + dy).min(fh - 1) * fw + (x * 2 + dx).min(fw - 1)) * 4 + c] as f64;
					let half = (f(0, 0) + f(1, 0) + f(0, 1) + f(1, 1)) / 4.0;
					let t = v[n + 1][(y * cw + x) * 4 + c] as f64;
					off += (half - t) * (half - t);
					sum[c] += t;
					sq[c] += t * t;
				}
			}
		}
		let k = (cw * ch) as f64;
		let spread: f64 = (0..4).map(|c| sq[c] / k - (sum[c] / k).powi(2)).sum();
		// Away from the next level by less than half of what that level's own texels are from their mean.
		if off / k <= (spread * 0.25).max(36.0) {
			out |= 1 << n;
		}
	}
	out
}

pub fn make(dev: &wgpu::Device, q: &wgpu::Queue, w: u32, h: u32, levels: &[Vec<u8>]) -> wgpu::TextureView {
	let t = dev.create_texture(&wgpu::TextureDescriptor {
		label: Some("ps2 texture"),
		size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
		mip_level_count: levels.len() as u32,
		sample_count: 1,
		dimension: wgpu::TextureDimension::D2,
		format: wgpu::TextureFormat::Rgba8Unorm,
		usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
		view_formats: &[],
	});
	for (i, px) in levels.iter().enumerate() {
		let (lw, lh) = ((w >> i).max(1), (h >> i).max(1));
		q.write_texture(
			wgpu::TexelCopyTextureInfo { texture: &t, mip_level: i as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
			px,
			wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(lw * 4), rows_per_image: Some(lh) },
			wgpu::Extent3d { width: lw, height: lh, depth_or_array_layers: 1 },
		);
	}
	t.create_view(&Default::default())
}

impl Cache {
	pub fn id(&mut self) -> u64 {
		self.next += 1;
		self.next
	}

	fn put(&mut self, content: u64, field: u64, view: impl FnOnce() -> (wgpu::TextureView, u32, u32, u8)) -> Pic {
		if let Some(s) = self.pics.get_mut(&content) {
			s.used = field;
			return s.pic.clone();
		}
		let (view, levels, links, low) = view();
		let pic = Pic { id: self.id(), view, levels, links, low };
		self.decoded += 1;
		self.pics.insert(content, Slot { pic: pic.clone(), used: field });
		pic
	}

	/// The palette as a row of texels (a target read as palette indices).
	pub fn palette(&mut self, dev: &wgpu::Device, q: &wgpu::Queue, field: u64, clut: &[[u8; 4]; 512]) -> Pic {
		let b: &[u8] = clut.as_flattened();
		self.put(xxh3_64_with_seed(b, 7), field, || (make(dev, q, 512, 1, &[b.to_vec()]), 1, 0, 0))
	}

	/// The texture of `cx` as it lies in `m` now. `upload(lo, hi)` = the number of the newest upload into these pages.
	pub fn get(&mut self, dev: &wgpu::Device, q: &wgpu::Queue, field: u64, m: &[u8], clut: &[[u8; 4]; 512], cx: &FCtx, upload: impl Fn(u32, u32) -> u64) -> Pic {
		let (w, h) = extent(cx);
		let psm = cx.tpsm();
		let (mxl, mmin) = ((cx.tex1 >> 2 & 7) as u32, cx.tex1 >> 6 & 7);
		let top = 31 - w.max(h).leading_zeros();
		let levels = if mxl > 0 && (2..=5).contains(&mmin) { mxl.min(6).min(top) } else { 0 };
		let pal = match psm {
			0x13 | 0x1b => xxh3_64(clut[..256].as_flattened()),
			0x14 | 0x24 | 0x2c => {
				let o = cx.clut_off as usize & 511;
				xxh3_64(clut[o..(o + 16).min(512)].as_flattened())
			}
			_ => 0,
		};
		let name = Name {
			tex0: cx.tex0 & 0x3_ffff_ffff,
			mips: if levels > 0 { [cx.mip1, cx.mip2, cx.tex1 & 0x3dc] } else { [0; 3] },
			size: (w, h),
			texa: if matches!(psm, 1 | 2 | 10) { cx.texa } else { 0 },
			pal,
		};
		let bases: Vec<(u32, u32, u32, u32)> = (0..=levels).map(|n| if n == 0 { (cx.tbp(), cx.tbw(), w, h) } else { let b = level_base(cx, n); (b.0, b.1, (w >> n).max(1), (h >> n).max(1)) }).collect();
		if let Some(&(content, seen, _)) = self.names.get(&name) {
			if self.pics.contains_key(&content) && bases.iter().all(|b| { let s = span(psm, b.0, b.1, 0, 0, b.2, b.3); upload(s.0, s.1) <= seen }) {
				let s = self.pics.get_mut(&content).unwrap();
				s.used = field;
				return s.pic.clone();
			}
		}
		let mut content = xxh3_64_with_seed(&[name.pal.to_le_bytes(), name.texa.to_le_bytes(), ((w as u64) << 32 | h as u64).to_le_bytes(), (psm as u64 | (cx.tbp() as u64 & 31) << 8 | (cx.tbw() as u64) << 16).to_le_bytes()].concat(), 3);
		let mut newest = 0;
		for &(bp, bw, lw, lh) in &bases {
			let (lo, hi) = span(psm, bp, bw, 0, 0, lw, lh);
			newest = newest.max(upload(lo, hi));
			let (a, b) = ((lo as usize * 256).min(m.len()), (hi as usize * 256).min(m.len()));
			content = xxh3_64_with_seed(&m[a..b], content ^ (bw as u64) << 40);
		}
		if self.names.len() > 20000 {
			self.names.clear();
		}
		self.names.insert(name, (content, newest, field));
		self.put(content, field, || {
			let v: Vec<Vec<u8>> = bases.iter().map(|b| decode(m, cx, clut, b.0, b.1, b.2, b.3)).collect();
			(make(dev, q, w, h, &v), v.len() as u32, links(&v, w, h), v.iter().flat_map(|l| l.iter().skip(3).step_by(4)).copied().min().unwrap_or(0))
		})
	}

	/// Drops what no field used for a while. True: some went (bind groups naming them must go too).
	pub fn sweep(&mut self, field: u64) -> bool {
		if field % 32 != 0 {
			return false;
		}
		let n = self.pics.len();
		self.pics.retain(|_, s| s.used + 90 > field);
		n != self.pics.len()
	}
}
