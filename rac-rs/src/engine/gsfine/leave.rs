//! What the finer picture owes the software GS when it stops (F1 left, 1x chosen): the frames it drew alone, and the pictures the game
//! read back (the backdrop of a pause). Without them a pause that is still open showed the backdrop of before.
use super::draw::{Fine, Kept};
use super::stream::Rect;
use super::target::PAGES;

/// A rectangle of the PS2 memory and its pixels, as `rd_px` gives them.
pub type Part = (Rect, Vec<u32>);

/// RGBA8 as a pixel of format `psm`.
fn pack(psm: u32, c: &[u8]) -> u32 {
	let [r, g, b, a] = [c[0], c[1], c[2], c[3]].map(u32::from);
	match psm {
		2 | 10 => r >> 3 | g >> 3 << 5 | b >> 3 << 10 | a >> 7 << 15,
		1 => r | g << 8 | b << 16,
		_ => r | g << 8 | b << 16 | a << 24,
	}
}

/// The PS2's own pixels (sample 0 of each) of a part of a fine picture `row` samples wide.
fn cut(px: &[u8], row: u32, n: u32, psm: u32, [x, y, w, h]: [u32; 4]) -> Vec<u32> {
	(y..y + h).flat_map(|yy| (x..x + w).map(move |xx| ((yy * n * row + xx * n) * 4) as usize)).map(|o| pack(psm, &px[o..o + 4])).collect()
}

impl Fine {
	/// The pixels nobody else has: (parts of the PS2 memory, pictures read back). `read`: a texture's pixels, after the commands.
	pub fn leave(&mut self, mut read: impl FnMut(Option<Vec<wgpu::CommandBuffer>>, &wgpu::Texture) -> Option<Vec<u8>>) -> (Vec<Part>, Vec<Part>) {
		let (mut mem, mut back) = (Vec::new(), Vec::new());
		for i in 0..self.targets.len() {
			if self.targets[i].is_some() {
				self.settle(i);
			}
		}
		let mut cmd = Some(self.flush());
		let n = self.n;
		for (i, t) in self.targets.iter().enumerate() {
			let Some(t) = t else { continue };
			let own: Vec<usize> = (0..PAGES).filter(|&p| self.map.own[p] as usize == i + 1).collect();
			if own.is_empty() {
				continue;
			}
			let Some(px) = read(cmd.take(), &t.tex) else { continue };
			for p in own {
				let Some((x, y)) = t.place(p) else { continue };
				// A palette picture in the upper byte is the memory's (target.rs `high`).
				let psm = if t.half { 2 } else { self.map.high[p] as u32 };
				let r = [x, y, 64, t.page_rows()];
				mem.push(([t.fbp, t.fbw, psm, x, y, 64, t.page_rows()], cut(&px, t.width() * n, n, psm, r)));
			}
		}
		for k in &self.kept {
			let Some((tex, ..)) = &k.fine else { continue };
			let Some(px) = read(cmd.take(), tex) else { continue };
			let (w, h) = (k.rect[5], k.rect[6]);
			back.push((k.rect, cut(&px, w * n, n, k.rect[2], [0, 0, w, h])));
		}
		(mem, back)
	}

	/// A picture the game read back before the finer picture began.
	pub fn know(&mut self, r: Rect, px: &[u32]) {
		for t in Self::tiles(&r) {
			let raw = (0..t[6]).flat_map(|y| (0..t[5]).map(move |x| (x, y))).map(|(x, y)| px[((t[4] - r[4] + y) * r[5] + t[3] - r[3] + x) as usize]).collect();
			self.kept.retain(|k| k.rect != t);
			self.kept.push(Kept { rect: t, fine: None, raw });
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_first_sample_of_each_pixel_is_the_ps2s() {
		// 2 x 1 pixels at 2 samples: the first of each, as 24, 32 and 16 bits.
		let px: Vec<u8> = [[8u8, 16, 24, 128], [1; 4], [255; 4], [1; 4], [9; 4], [9; 4], [9; 4], [9; 4]].concat();
		assert_eq!(cut(&px, 4, 2, 0, [0, 0, 2, 1]), [0x8018_1008, 0xffff_ffff]);
		assert_eq!(cut(&px, 4, 2, 1, [0, 0, 2, 1]), [0x18_1008, 0xff_ffff]);
		assert_eq!(cut(&px, 4, 2, 2, [0, 0, 1, 1]), [1 | 2 << 5 | 3 << 10 | 1 << 15]);
	}
}
