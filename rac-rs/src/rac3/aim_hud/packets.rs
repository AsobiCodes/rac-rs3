//! The sight is a marked textured strip. B40 sends an extra TEST packet
//! between the texture flush and blend. The player's B49 saves omit it.
use super::{Icon, Job, State};
use rac_engine::gsfull::direct::{Direct, TexturedStrip, take_textured_strip};

#[cfg(test)]
mod tests;

// [UI-H]
/// The three independent PAL lock triangles share a single state block.
/// Validate the whole group, including the actual CLUT, before taking it.
pub(super) fn targets(jobs:&mut [Job], state:&mut State) -> Option<[Icon;3]> {
	rac_engine::gsfull::direct::take_textured_triplet(jobs, |run,dma| {
		let first = &run[0];
		sight(first,dma)?;
		for s in run {
			if (s.prim,s.tex0,s.depths) != (first.prim,first.tex0,first.depths)
				|| s.uv != [1./64.,1./64.,63./64.,63./64.] { return None; }
		}
		let (pixels,palette) = first.indexed8(dma)?;
		let texture = state.texture(pixels,palette)?;
		if state.shape(&texture) != Some(super::Shape::Target) { return None; }
		Some(std::array::from_fn(|i| Icon {
			texture:texture.clone(), corners:corners(run[i].xy),
			uv:run[i].uv, colour:run[i].colour,
		}))
	})
}
// [/UI-H]

pub(super) fn corners(p: [[f32; 2]; 4]) -> [[f32; 2]; 4] {
	// The nominal centre of the game's 512x448 pixel grid is 0x7ff8 in
	// 12.4 coordinates, including its half pixel. Retain translated sights.
	let centre: [f32; 2] = std::array::from_fn(|k| p.iter().map(|c| c[k]).sum::<f32>() * 0.25);
	let origin = if centre.iter().all(|c| (c - 32760.).abs() <= 16.) { centre } else { [32760.; 2] };
	p.map(|[x, y]| [0.5 + (x - origin[0]) / (512. * 16.), 0.5 + (y - origin[1]) / (448. * 16.)])
}

fn sight(strip: &TexturedStrip, mut dma: Direct<'_>) -> Option<()> {
	// The other HUD strips seen with this primitive use 0xfffff0.
	if strip.prim != 0x154 || strip.depths != [0xfffff3; 4] || (strip.tex0 >> 20) & 0x3fff != 0x1993 {
		return None;
	}
	let blend = dma.previous()?;
	if blend.len() != 8 || blend[6] != 0x42 { return None; }
	let state = dma.previous()?;
	if state.len() == 16 && state[..8] == [0x8001, 0x30000000, 0xeee, 0, 0x5380b, 0, 0x47, 0] {
		// Original explicit TEST path, including its variable UV rectangle.
		return Some(());
	}
	// Inherited TEST has a less distinctive sequence. Require the captured
	// flush, blend, T8 flags and UV inset. TEX0 bases move between levels.
	const BASES: u64 = 0x3fff | (0x3fff << 37);
	(state.len() == 12 && state[..8] == [0x8001, 0x20000000, 0xee, 0, 1, 0, 0x3f, 0]
		&& blend == [0x8001, 0x10000000, 14, 0, 0x44, 0x80, 0x42, 0]
		&& strip.tex0 & !BASES == 0x8000_0005_9930_4000
		&& strip.uv == [1. / 64., 1. / 64., 63. / 64., 63. / 64.]).then_some(())
}

/// One line per texture address, for the player's log.
fn missing(tex0: u64) {
	static SEEN: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());
	let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
	if seen.len() < 32 && !seen.contains(&tex0) {
		seen.push(tex0);
		eprintln!("aim HUD: sight without its picture in this field's list, tex0 {tex0:#x}: own shape");
	}
}

/// `drawn`: our own shape goes on the screen (Modern 3.0), only the strip's place and tint count. So a strip whose texels are not in this
/// field's list is a sight as well: it keeps the last sight's picture (our shape is chosen by it), or a blank one.
pub(super) fn take(jobs: &mut [Job], state: &mut State, drawn: bool) -> Option<Icon> {
	take_textured_strip(jobs, |strip, dma| {
		sight(strip, dma)?;
		let texture = strip.indexed8(dma).and_then(|(pixels, palette)| state.texture(pixels, palette));
		if texture.is_none() && drawn { missing(strip.tex0); }
		Some(Icon {
			texture: texture.or_else(|| drawn.then(|| state.last()))?,
			corners: corners(strip.xy),
			uv: strip.uv,
			colour: strip.colour,
		})
	})
}
