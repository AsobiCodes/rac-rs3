//! Borrow marked VIF1 DIRECT blocks without rasterizing them. A pack may
//! replace a complete four-vertex GIF strip after identifying its own draw.
use ee_oracle::gs::Job;

/// Reverse cursor within one DMA job. No VRAM or prior-field fallback.
#[derive(Clone, Copy)]
pub struct Direct<'a> {
	words: &'a [u32],
	marks: &'a [(usize, u32)],
	end: usize,
}

impl<'a> Direct<'a> {
	/// The phase-2 tag supplies DIRECT and its exact quadword count.
	/// Skip empty NEXT tags. Stop on any other VIF command or bad boundary.
	pub fn previous(&mut self) -> Option<&'a [u32]> {
		loop {
			let (&(start, 0), rest) = self.marks.split_last()? else { return None };
			let (&(tag, 2), rest) = rest.split_last()? else { return None };
			let data = self.words.get(start..self.end)?;
			let command = self.words.get(tag..start)?;
			self.marks = rest;
			self.end = tag;
			if data.is_empty() && command == [0, 0] { continue; }
			if data.is_empty() || data.len() % 4 != 0 || data.len() / 4 > 0xffff
				|| command != [0, 0x50000000 | (data.len() / 4) as u32] {
				return None;
			}
			return Some(data);
		}
	}

	/// Find the latest BITBLTBUF for this destination. Other addresses and
	/// intervening state packets are allowed. A different shape or malformed
	/// IMAGE transfer to the same address invalidates any older upload.
	fn upload(mut self, dest: u32, w: u32, h: u32, q: u32) -> Option<&'a [u32]> {
		let mut payload = self.previous()?;
		while let Some(header) = self.previous() {
			if header.len() >= 8 && header[6] == 0x50 && (header[5] & 0x3fff) == (dest & 0x3fff) {
				return (payload.len() == 4 * q as usize && header == [
					3, 0x10000000, 14, 0,
					0, dest, 0x50, 0,
					w, h, 0x52, 0,
					0, 0, 0x53, 0,
					0x8000 | q, 0x08000000, 0, 0,
				]).then_some(payload);
			}
			payload = header;
		}
		None
	}
}

/// One TEX0_1, PRIM, RGBAQ and four UV/XYZ2 pairs in a GIF register list.
/// XY values are raw unsigned 12.4 coordinates in UV corner order.
pub struct TexturedStrip {
	pub tex0: u64,
	pub prim: u32,
	pub colour: [f32; 4],
	pub xy: [[f32; 2]; 4],
	pub depths: [u32; 4],
	pub uv: [f32; 4],
}

impl TexturedStrip {
	fn decode(g: &[u32]) -> Option<Self> {
		if g.len() != 28 || g[..4] != [0x8001, 0xb4000000, 0x35353106, 0x535] || g[6] & 7 != 4 {
			return None;
		}
		let tex0 = g[4] as u64 | (g[5] as u64) << 32;
		let du = (16u32 << ((tex0 >> 26) & 15)) as f32;
		let dv = (16u32 << ((tex0 >> 30) & 15)) as f32;
		let uv = |i: usize| [(g[i] & 0x3fff) as f32 / du, ((g[i] >> 16) & 0x3fff) as f32 / dv];
		let [u, v] = uv(10);
		let [s, t] = uv(22);
		if uv(14) != [s, v] || uv(18) != [u, t] || u == s || v == t { return None; }
		Some(Self {
			tex0, prim: g[6],
			colour: g[8].to_le_bytes().map(|b| b as f32 / 128.),
			xy: [12, 16, 24, 20].map(|i| [(g[i] & 65535) as f32, (g[i] >> 16) as f32]),
			depths: [g[13], g[17], g[25], g[21]],
			uv: [u, v, s, t],
		})
	}

	/// Whole-image T8 uploads with a 16x16, 32-bit CSM1 CLUT.
	/// Return the original indexed pixels and palette, in that order.
	pub fn indexed8<'a>(&self, before: Direct<'a>) -> Option<(&'a [u32], &'a [u32])> {
		if (self.tex0 >> 20) & 63 != 0x13 || (self.tex0 >> 51) & 31 != 0 { return None; }
		let w = 1u32 << ((self.tex0 >> 26) & 15);
		let h = 1u32 << ((self.tex0 >> 30) & 15);
		if w * h % 16 != 0 || w * h / 16 > 0x7fff { return None; }
		let dest = 0x13000000 | ((self.tex0 as u32 >> 14) & 63) << 16 | (self.tex0 as u32 & 0x3fff);
		let clut = 0x10000 | ((self.tex0 >> 37) as u32 & 0x3fff);
		Some((before.upload(dest, w, h, w * h / 16)?, before.upload(clut, 16, 16, 64)?))
	}
}

/// Search last draw first. Only the accepted strip's two register-list
/// words change. XYZ2 becomes XYZ3, preserving writes without drawing.
pub fn take_textured_strip<T>(jobs: &mut [Job], mut accept: impl FnMut(&TexturedStrip, Direct<'_>) -> Option<T>) -> Option<T> {
	for job in jobs.iter_mut().rev() {
		let Job::Vif1(words, marks, _) = job else { continue };
		for (k, &(i, phase)) in marks.iter().enumerate().rev() {
			if phase != 0 || words.get(i) != Some(&0x8001) || words.get(i + 2) != Some(&0x35353106) { continue; }
			let end = marks.get(k + 1).map_or(words.len(), |&(n, _)| n);
			if end != i + 28 { continue; }
			let mut dma = Direct { words, marks: &marks[..=k], end };
			let Some(strip) = dma.previous().and_then(TexturedStrip::decode) else { continue };
			let Some(selected) = accept(&strip, dma) else { continue };
			words[i + 2..i + 4].copy_from_slice(&[0x3d3d3106, 0xd3d]);
			return Some(selected);
		}
	}
	None
}

// [UI-H]
/// Three adjacent strips sharing one upload. Validate the entire run before
/// changing any registers. The pack still owns the state and texture checks.
pub fn take_textured_triplet<T>(jobs: &mut [Job],
	mut accept: impl FnMut(&[TexturedStrip;3], Direct<'_>) -> Option<T>) -> Option<T> {
	for job in jobs.iter_mut().rev() {
		let Job::Vif1(words, marks, _) = job else { continue };
		for (k, &(i, phase)) in marks.iter().enumerate().rev() {
			if phase != 0 || k < 5 || words.get(i+2) != Some(&0x35353106) { continue; }
			let end = marks.get(k+1).map_or(words.len(), |&(n,_)| n);
			if end != i+28 || i < 60 || marks[k-2] != (i-30,0) || marks[k-4] != (i-60,0) { continue; }
			let mut dma = Direct { words, marks:&marks[..=k], end };
			let mut strip = || dma.previous().and_then(TexturedStrip::decode);
			let (Some(c),Some(b),Some(a)) = (strip(),strip(),strip()) else { continue };
			let Some(out) = accept(&[a,b,c],dma) else { continue };
			for j in [i-60,i-30,i] {
				words[j+2..j+4].copy_from_slice(&[0x3d3d3106,0xd3d]);
			}
			return Some(out);
		}
	}
	None
}
// [/UI-H]

#[cfg(test)]
mod tests {
	use super::*;

	fn chain(parts: &[&[u32]]) -> Job {
		let mut words = Vec::new();
		let mut marks = vec![(0, 0)];
		for &part in parts {
			marks.push((words.len(), 2));
			words.extend([0, if part.is_empty() { 0 } else { 0x50000000 | (part.len() / 4) as u32 }]);
			marks.push((words.len(), 0));
			words.extend_from_slice(part);
		}
		Job::Vif1(words, marks, 0)
	}

	#[test]
	fn upload_uses_latest_destination_or_fails_closed() {
		let header = [3,0x10000000,14,0,0,0x10042,0x50,0,2,2,0x52,0,0,0,0x53,0,0x8001,0x08000000,0,0];
		let mut wrong = header;
		wrong[8] = 4;
		for (last, expected) in [(header, Some(&[2u32; 4][..])), (wrong, None)] {
			let Job::Vif1(w, marks, _) = chain(&[&header, &[1; 4], &last, &[2; 4], &[], &[0; 8]]) else { unreachable!() };
			let dma = Direct { words: &w, marks: &marks, end: w.len() };
			assert_eq!(dma.upload(0x10042, 2, 2, 1), expected);
		}
	}

	#[test]
	fn wrong_direct_length_or_phase_stops_the_cursor() {
		let Job::Vif1(mut words, mut marks, _) = chain(&[&[7; 4], &[], &[8; 8]]) else { unreachable!() };
		let mut dma = Direct { words: &words, marks: &marks, end: words.len() };
		assert_eq!(dma.previous(), Some(&[8; 8][..]));
		assert_eq!(dma.previous(), Some(&[7; 4][..]));
		assert!(dma.previous().is_none());
		words[1] = 0x50000002;
		let mut dma = Direct { words: &words, marks: &marks[..3], end: 6 };
		assert!(dma.previous().is_none());
		words[1] = 0x50000001;
		marks[1].1 = 0;
		let mut dma = Direct { words: &words, marks: &marks[..3], end: 6 };
		assert!(dma.previous().is_none());
	}
}
