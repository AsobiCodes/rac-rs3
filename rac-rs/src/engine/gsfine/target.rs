//! The frame buffers of the fine picture: one texture per (FRAME base, width) with N x N samples per PS2 pixel, and which memory page
//! (64 x 32 pixels, 64 x 64 in 16 bits) lies newest in which of them. A page nobody drew is the PS2 memory's.

pub const PAGES: usize = 512;

/// A part of a page that newer data in the PS2 memory covers: x0, y0, x1, y1 in target pixels, colour only (24 bits).
pub type Patch = ([u32; 4], bool);

pub struct Target {
	pub id: u64,
	pub fbp: u32,
	pub fbw: u32,
	/// Rows (PS2 pixels) of the texture.
	pub rows: u32,
	/// 16-bit frame.
	pub half: bool,
	pub tex: wgpu::Texture,
	pub view: wgpu::TextureView,
	/// A copy of parts of it for draws that read what they draw over: id, texture, view.
	pub under: Option<(u64, wgpu::Texture, wgpu::TextureView)>,
	pub used: u64,
	pub patches: Vec<Patch>,
	/// The rectangle known to be its own (x0, y0, x1, y1) at `Map::epoch`.
	pub mine: ([u32; 4], u64),
}

impl Target {
	pub fn page_rows(&self) -> u32 {
		if self.half { 64 } else { 32 }
	}
	pub fn width(&self) -> u32 {
		self.fbw * 64
	}
	/// Memory page of target page (`px`, `py`).
	pub fn page(&self, px: u32, py: u32) -> usize {
		((self.fbp / 32 + py * self.fbw + px) as usize) % PAGES
	}
	/// Where memory page `page` lies in it (pixels), None: outside.
	pub fn place(&self, page: usize) -> Option<(u32, u32)> {
		let d = (page as u32).checked_sub(self.fbp / 32)?;
		let (x, y) = (d % self.fbw * 64, d / self.fbw * self.page_rows());
		(y < self.rows).then_some((x, y))
	}
}

#[derive(Default)]
pub struct Map {
	/// Per page the target (index + 1) that holds its newest pixels, 0 = the PS2 memory.
	pub own: Vec<u16>,
	/// Per page the number of its newest upload.
	pub up: Vec<u64>,
	/// Per page: the upper 8 bits (palette pictures in a frame's unused byte) are the PS2 memory's: no draw wrote alpha there since.
	pub high: Vec<bool>,
	pub count: u64,
	/// Changes with every change of an owner.
	pub epoch: u64,
}

impl Map {
	pub fn new() -> Map {
		Map { own: vec![0; PAGES], up: vec![0; PAGES], high: vec![true; PAGES], count: 0, epoch: 1 }
	}

	/// The newest upload into blocks [lo, hi).
	pub fn newest(&self, lo: u32, hi: u32) -> u64 {
		let (a, b) = (lo as usize / 32, (hi as usize).div_ceil(32).min(PAGES));
		self.up.get(a..b).map_or(0, |v| v.iter().copied().max().unwrap_or(0))
	}

	pub fn set(&mut self, page: usize, t: u16) {
		if self.own[page] != t {
			self.own[page] = t;
			self.epoch += 1;
		}
	}
}
