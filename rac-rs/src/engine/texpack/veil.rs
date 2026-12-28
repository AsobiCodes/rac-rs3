//! The game's own picture decides what is see-through. A replacement must not turn a surface solid that the game has half-transparent
//! everywhere: when it does, it takes the game's alpha, smoothed to its size. Used by the pictures of live bodies (`keep`) and by every
//! texture of a level (`of_level`, `keep_file`). Switches: RAC_VEIL=0 (off), RAC_TUNE disc_alpha=0 (only pictures wholly without alpha, live
//! bodies only).
use super::dds::{Fmt, Image};
use rac_formats::level::Texture;
use std::{collections::HashMap, sync::Arc};

/// No texel above this is solid (`Scene::blend_only` has the same bound).
const SOLID: u8 = 250;

fn on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var_os("RAC_VEIL").is_none_or(|v| v != "0"))
}

fn wide() -> bool {
	crate::devtune::f32("disc_alpha", 0.) > 0.5
}

/// Nowhere solid, and not an empty page.
pub fn see_through(t: &Texture) -> bool {
	(1..=SOLID).contains(&t.rgba.iter().map(|p| p[3]).max().unwrap_or(0))
}

/// A framed pane: one even half-transparent sheet over most of the picture, and solid only in its bars or rim (at most a fifth of it). The console
/// blends such a surface like any other glass. Not a coat with dirt or gloss in its alpha (no even sheet), not a cut-out (no sheet at all).
/// RAC_TUNE framed_panes=0: a single solid texel makes the whole picture solid.
pub fn framed(t: &Texture) -> bool {
	if t.rgba.is_empty() || crate::devtune::f32("framed_panes", 1.) < 0.5 {
		return false;
	}
	let mut h = [0usize; 256];
	t.rgba.iter().for_each(|p| h[usize::from(p[3])] += 1);
	let n = t.rgba.len();
	let solid: usize = h[usize::from(SOLID) + 1..].iter().sum();
	let glass: usize = h[16..=235].iter().sum();
	solid > 0 && solid * 5 <= n && glass * 20 >= n * 9 && (24..=200).any(|c| h[c - 12..=c + 12].iter().sum::<usize>() * 20 >= n * 9)
}

/// What is wrong with the cover of a replacement.
#[derive(PartialEq, Debug)]
enum Wrong {
	/// A few solid texels in a picture of the right thickness.
	Specks,
	Solid,
}

fn solid_share(t: &Texture) -> f32 {
	t.rgba.iter().filter(|p| p[3] > SOLID).count() as f32 / t.rgba.len().max(1) as f32
}

fn wrong(original: &Texture, n: usize, alpha: impl Iterator<Item = u8>) -> Option<Wrong> {
	let (mut solid, mut sum) = (0usize, 0u64);
	for a in alpha {
		solid += usize::from(a > SOLID);
		sum += u64::from(a);
	}
	if solid_share(original) > 0. {
		return (solid as f32 / n as f32 > solid_share(original) * 1.5 + 0.1).then_some(Wrong::Solid);
	}
	if !wide() {
		return (solid == n).then_some(Wrong::Solid);
	}
	let own = original.rgba.iter().map(|p| u64::from(p[3])).sum::<u64>() as f32 / original.rgba.len() as f32;
	let thick = sum as f32 / n as f32 > own * 1.5 + 32.;
	if thick || solid * 100 > n { Some(Wrong::Solid) } else { (solid > 0).then_some(Wrong::Specks) }
}

/// Writes the right alpha into `new` (RGBA bytes, `nw` x `nh`).
fn mend(original: &Texture, nw: usize, nh: usize, new: &mut [u8], how: Wrong) {
	if how == Wrong::Specks {
		new.iter_mut().skip(3).step_by(4).for_each(|a| *a = (*a).min(SOLID));
		return;
	}
	let (w, h) = (original.w, original.h);
	let alpha = |x: usize, y: usize| f32::from(original.rgba[y % h * w + x % w][3]);
	// The place of a new texel's centre between the two old ones around it; the pictures repeat.
	let place = |i: usize, n: usize, old: usize| {
		let at = (i as f32 + 0.5) * old as f32 / n as f32 - 0.5 + old as f32;
		(at as usize, at.fract())
	};
	for y in 0..nh {
		let (y0, fy) = place(y, nh, h);
		for x in 0..nw {
			let (x0, fx) = place(x, nw, w);
			let row = |y: usize| alpha(x0, y) * (1.0 - fx) + alpha(x0 + 1, y) * fx;
			new[(y * nw + x) * 4 + 3] = (row(y0) * (1.0 - fy) + row(y0 + 1) * fy).round() as u8;
		}
	}
}

fn sound(t: &Texture) -> bool {
	t.w > 0 && t.h > 0 && t.rgba.len() == t.w * t.h
}

/// `key` only names the picture in the log.
pub fn keep(key: u32, original: &Texture, new: &mut Texture) {
    if let Some(how) = repair(original, new) { apply(key, original, new, how); }
}

fn repair(original: &Texture, new: &Texture) -> Option<Wrong> {
    if !on() || !sound(original) || !sound(new) || !(see_through(original) || framed(original)) {
        return None;
    }
    wrong(original, new.rgba.len(), new.rgba.iter().map(|p| p[3]))
}

/// Copy only when the replacement needs a different alpha plane.
pub(crate) fn repaired(key: u32, original: &Texture, new: &Texture) -> Option<Texture> {
    let how = repair(original, new)?;
    let mut image = Texture { w: new.w, h: new.h, rgba: new.rgba.clone() };
    apply(key, original, &mut image, how);
    Some(image)
}

fn apply(key: u32, original: &Texture, new: &mut Texture, how: Wrong) {
    eprintln!("texpack: picture {key:#x} too solid for a see-through surface ({how:?}): the game's alpha kept");
	mend(original, new.w, new.h, new.rgba.as_flattened_mut(), how);
}

/// The pictures of a level that are nowhere solid, of the textures `keys`; without disc_alpha the framed panes of live bodies only.
pub(super) fn of_level(keys: impl Iterator<Item = u32>, textures: &HashMap<u32, Texture>) -> HashMap<u32, Arc<Texture>> {
	if !on() {
		return HashMap::new();
	}
	let glass = |k: u32, t: &Texture| wide() && see_through(t) || k >> 16 == 1 && framed(t);
	let copy = |t: &Texture| Arc::new(Texture { w: t.w, h: t.h, rgba: t.rgba.clone() });
	keys.filter_map(|k| textures.get(&k).filter(|t| sound(t) && glass(k, t)).map(|t| (k, copy(t)))).collect()
}

/// `keep` for a file of a level's texture, all its levels. The size in memory stays: a packed picture is packed again as BC3.
pub(super) fn keep_file(key: u32, original: &Texture, image: &mut Image) {
	let unpacked = |i: usize, bytes: &[u8]| -> Option<Vec<u8>> {
		let (w, h) = ((image.w >> i).max(1), (image.h >> i).max(1));
		match image.fmt {
			Fmt::Rgba8 => None,
			Fmt::Bc7 => super::bc7dec::decode_level(w, h, bytes).ok(),
			f => Some(super::bc::decode(f, w, h, bytes)),
		}
	};
	let Some(first) = image.levels.first() else { return };
	let open = unpacked(0, first);
	let px = open.as_ref().unwrap_or(first);
	let Some(how) = wrong(original, (px.len() / 4).max(1), px.iter().skip(3).step_by(4).copied()) else { return };
	let solid = how == Wrong::Solid;
	eprintln!("texpack: texture {key:#x} too solid for a see-through surface ({how:?}): the game's alpha kept");
	let packed = image.fmt != Fmt::Rgba8;
	let mut levels = Vec::with_capacity(image.levels.len());
	for (i, bytes) in image.levels.iter().enumerate() {
		let (w, h) = ((image.w >> i).max(1), (image.h >> i).max(1));
		let mut px = if packed { let Some(p) = unpacked(i, bytes) else { return }; p } else { bytes.clone() };
		mend(original, w as usize, h as usize, &mut px, if solid { Wrong::Solid } else { Wrong::Specks });
		levels.push(if packed { super::bcenc::encode_bc3(&px, w, h) } else { px });
	}
	image.levels = levels;
	if packed {
		image.fmt = Fmt::Bc3;
	}
}

#[test]
fn private_repair_matches_in_place() {
    let original = Texture { w: 2, h: 1, rgba: vec![[7; 4], [100; 4]] };
    let mut image = Texture { w: 3, h: 2, rgba: vec![[190, 10, 0, 255]; 6] };
    let result = repaired(9, &original, &image).map_or_else(|| image.rgba.clone(), |t| t.rgba);
    keep(9, &original, &mut image);
    assert_eq!(image.rgba, result);
}

