//! PAL movie directory, sampled by the existing menu-art worker. Never initialize a player or audio stream.
use rac_engine::fmv::{
	mpeg2::{Decoder, Frame},
	pss::{DiscReader, Packet, PssDemuxer},
};
use rac_formats::iso::Disc;
pub const BASE: u16 = 0xf900;
type Image = (u32, u32, Vec<u8>);
pub fn still(iso: &str, index: u16) -> Option<Image> {
	if index >= 100 {
		return None;
	}
	let mut disc = Disc::open(std::path::Path::new(iso)).ok()?;
	let table = disc.read_bytes(1001, 0x648).ok()?;
	let word = |i: usize| u32::from_le_bytes(table[i..i + 4].try_into().unwrap());
	if word(0) != 0x648 {
		return None;
	}
	let at = 16 + index as usize * 16;
	let offset = word(at);
	let len = word(at + 4) as u64;
	let sector = word(4).checked_add(offset)?;
	if offset == 0 || len < 2048 || sector as u64 + len.div_ceil(2048) > disc.sector_count {
		return None;
	}
	// A small bounded prefix keeps art requests independent of feature length.
	let mut ps = PssDemuxer::new(DiscReader::new(&mut disc, sector, len.min(5 * 1024 * 1024)));
	let mut decoder = Decoder::new();
	let mut n = 0;
	while let Ok(Some(packet)) = ps.next_packet() {
		if let Packet::Video { data, pts, .. } = packet {
			decoder.push(&data, pts);
			while let Some(frame) = decoder.next_frame() {
				n += 1;
				if n >= 38 && frame.y.iter().step_by(97).any(|&v| v > 110) {
					return rgba(frame);
				}
				if n >= 72 {
					return None;
				}
			}
		}
	}
	None
}
fn rgba(f: Frame) -> Option<Image> {
	let w = f.width as usize;
	let h = f.height as usize;
	let stride = w.div_ceil(2);
	let mut image = Vec::with_capacity(w * h * 4);
	for y in 0..h {
		for x in 0..w {
			let i = (y / 2) * stride + x / 2;
			let l = 1.164 * (*f.y.get(y * w + x)? as f32 - 16.);
			let u = *f.cb.get(i)? as f32 - 128.;
			let v = *f.cr.get(i)? as f32 - 128.;
			image.extend_from_slice(&[(l + 1.596 * v) as u8, (l - 0.392 * u - 0.813 * v) as u8, (l + 2.017 * u) as u8, 255]);
		}
	}
	Some((f.width, f.height, image))
}
