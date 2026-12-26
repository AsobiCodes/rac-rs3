//! The size of the fast renderer's own pictures: the size the game draws its scene at (after the upscaler's step), any width and height.
//! One size at a time, because there is one renderer at a time. `set` comes before the screen-sized resources are made (`Renderer::resize`).
//!
//! The shaders were written for 2560 x 1440. `shader` puts the size of the frame's uniform in the place of those numbers, as the last step
//! before a module is made, so one program serves every size: no variant per resolution, no new shader group.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

static SIZE: AtomicU32 = AtomicU32::new(2560 | 1440 << 16);
/// Depth tiles of 16 pixels and of 64: fixed line lengths, enough for the largest picture (`MAX`).
pub(crate) const TILES: [u32; 2] = [320, 135];
pub(crate) const COARSE: [u32; 2] = [80, 34];
pub const MAX: [u32; 2] = [5120, 2160];
/// The free float of the frame's uniform that carries the size (`cam.params[11].w`).
pub(crate) const SLOT: usize = 71;
/// `cam.params[5].w`: finished width / calculated width.
pub(crate) const DETAIL: usize = 47;

pub fn get() -> (u32, u32) {
	let v = SIZE.load(Relaxed);
	(v & 0xffff, v >> 16)
}
pub(crate) fn w() -> u32 {
	get().0
}
pub(crate) fn h() -> u32 {
	get().1
}
pub(crate) fn set((w, h): (u32, u32)) {
	SIZE.store(w | h << 16, Relaxed);
}
/// The size as the bits of that float. Height 128 and up keeps it a normal number.
pub(crate) fn bits() -> f32 {
	f32::from_bits(SIZE.load(Relaxed))
}
/// Work groups of `n` x `n` pixels.
pub(crate) fn groups(n: u32) -> (u32, u32) {
	(w().div_ceil(n), h().div_ceil(n))
}
pub(crate) fn quarter() -> (u32, u32) {
	(w().div_ceil(4), h().div_ceil(4))
}

/// The size to calculate for a scene picture of `w` x `h`: the same, unless it is over `MAX` or over `pixels`; then smaller in the same
/// shape and enlarged by the merge.
pub fn fit(w: u32, h: u32, pixels: f64) -> (u32, u32) {
	let (w, h) = (w.max(16), h.max(128));
	let k = (MAX[0] as f64 / w as f64).min(MAX[1] as f64 / h as f64).min((pixels / (w as f64 * h as f64)).sqrt());
	if k >= 1.0 { (w, h) } else { (((w as f64 * k) as u32).max(16), ((h as f64 * k) as u32).max(128)) }
}

fn word(c: u8) -> bool {
	c.is_ascii_alphanumeric() || c == b'_'
}

/// `from` as a whole word or number (never part of a longer one, never the digits behind a point).
fn swap(text: &str, from: &str, to: &str) -> String {
	let b = text.as_bytes();
	let mut out = String::with_capacity(text.len() + 256);
	let mut done = 0;
	for (i, _) in text.match_indices(from) {
		let end = i + from.len();
		let before = i > 0 && (word(b[i - 1]) || b[i - 1] == b'.');
		if before || b.get(end).is_some_and(|&c| word(c)) {
			continue;
		}
		out.push_str(&text[done..i]);
		out.push_str(to);
		done = end;
	}
	out.push_str(&text[done..]);
	out
}

const CAM: &str = "\nfn scrSize()->vec2f{let b=bitcast<u32>(cam.params[11].w);return vec2f(f32(b&65535u),f32(b>>16u));}\nfn fineHalf()->f32{return scrSize().x*.5*cam.params[5].w;}\n";
const LENS: &str = "\nfn scrSize()->vec2f{return lensView[6].xy;}\n";
/// Texel size of a texture bank, not of the screen (`geology.rs`).
const BANK: &str = "1./1280.";

pub(crate) fn shader(text: &str) -> Option<String> {
	let cam = text.contains("var<uniform> cam:Frame;");
	let lens = text.contains("var<uniform> lensView:array<vec4f,6>;");
	if !cam && !lens {
		return None;
	}
	let mut s = text.replace(BANK, "@bank@");
	s = s.replace("const wh=vec2f(2560.,1440.);", "").replace("lensView:array<vec4f,6>", "lensView:array<vec4f,7>");
	s = swap(&s, "wh", "scrSize()");
	for v in ["vec2f(2560.,1440.)", "vec2f(2560,1440)"] {
		s = s.replace(v, "scrSize()");
	}
	for v in ["vec2f(1280.,720.)", "vec2f(1280,720)"] {
		s = s.replace(v, "(scrSize()*.5)");
	}
	s = s.replace("vec2u(2560u,1440u)/STEP", "(vec2u(scrSize())+STEP-1u)/STEP");
	s = s.replace("vec2i(2559,1439)", "vec2i(scrSize())-1").replace("vec2i(1279,719)", "vec2i(textureDimensions(volume))-1");
	// How fine a surface is read follows the size of the finished picture (`Renderer::detail`): under DLSS / FSR that is more than is calculated.
	if cam {
		for (from, to) in [("1280./(cam.r.w", "fineHalf()/(cam.r.w"), ("1280./max(", "fineHalf()/max("), ("/(1280.*", "/(fineHalf()*"), ("*z*cam.r.w/1280.", "*z*cam.r.w/fineHalf()")] {
			s = s.replace(from, to);
		}
	}
	s = swap(&s, "1280.", "(scrSize().x*.5)");
	s = swap(&s, "720.", "(scrSize().y*.5)");
	// Outside the last whole tile a cell would land in the last one of the picture.
	s = s.replace("fn collectCell(p:vec2u,metal:bool) {", "fn collectCell(p:vec2u,metal:bool) { if(any(p*STEP>=vec2u(scrSize()))){return;}");
	// The grid of the lamps is 16 x 9 over the whole picture.
	s = s.replace("u32(p.x)/160u+16u*(u32(p.y)/160u+9u*h)", "min(15u,u32(p.x)*16u/u32(scrSize().x))+16u*(min(8u,u32(p.y)*9u/u32(scrSize().y))+9u*h)");
	// Depth tiles.
	for (from, to) in [
		("pyramid[g.x+160u*g.y]", "pyramid[g.x+320u*g.y]"),
		("id.y>=23u", "id.y>=34u"),
		("min(id.y*4u+j,89u)*160u", "min(id.y*4u+j,134u)*320u"),
		("pyramid[14400u+id.x+id.y*40u]", "pyramid[43200u+id.x+id.y*80u]"),
		("select(0u,14400u,large)", "select(0u,43200u,large)"),
		("select(160u,40u,large)", "select(320u,80u,large)"),
		("pyramid[j*160u+i]", "pyramid[j*320u+i]"),
		("(id.y/8u)*160u+id.x/8u", "(id.y/8u)*320u+id.x/8u"),
		("g.y*160u+g.x", "g.y*320u+g.x"),
		("tiles[160*y+x]", "tiles[320*y+x]"),
	] {
		s = s.replace(from, to);
	}
	s = s.replace("@bank@", BANK);
	s.push_str(if cam { CAM } else { LENS });
	Some(s)
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn sizes() {
		assert_eq!(fit(2560, 1440, 8.3e6), (2560, 1440));
		assert_eq!(fit(1707, 960, 8.3e6), (1707, 960));
		assert_eq!(fit(3840, 2160, 8.3e6), (3840, 2160));
		let (w, h) = fit(7680, 2160, 8.3e6);
		assert!(w <= 5120 && w * h <= 8_300_000 && (w as f32 / h as f32 - 7680. / 2160.).abs() < 0.01);
		let (w, h) = fit(3840, 2160, 3_686_400.);
		assert!((2559..=2560).contains(&w) && (1439..=1440).contains(&h));
	}
	#[test]
	fn whole_words_only() {
		assert_eq!(swap("wh*.5 which .1280. x/1280. 11280. 1280.5", "1280.", "S"), "wh*.5 which .1280. x/S 11280. 1280.5");
		assert_eq!(swap("(wh*.5)white(wh)", "wh", "S"), "(S*.5)white(S)");
	}
	#[test]
	fn nothing_of_the_old_size_is_left() {
		for t in [include_str!("../visibility.wgsl"), include_str!("../light.wgsl"), include_str!("../world_area.wgsl"), include_str!("../post.wgsl"),
			include_str!("../ordered.wgsl"), include_str!("../reef.wgsl"), include_str!("../glass.wgsl"), include_str!("../lush.wgsl")] {
			let s = shader(t).unwrap();
			for old in ["2560", "1440", "/1280", "(1280", "14400u", "160u"] {
				assert!(!s.contains(old), "{old}");
			}
		}
	}
}
