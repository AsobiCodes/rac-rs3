//! The sight as the game asked for it (`retail_ui::sight`), for fields in which its strip is no longer made. The same choice as
//! `packets.rs` makes from the draw list: first the three equal lock triangles, then the last strip of the field.
use super::{Icon, Shape, State, packets::corners};
use crate::retail_ui::sight::Strip;

const WHOLE: [f32; 4] = [1. / 64., 1. / 64., 63. / 64., 63. / 64.];

pub(super) fn targets(strips: &mut Vec<Strip>, state: &mut State) -> Option<[Icon; 3]> {
	for i in (0..strips.len().saturating_sub(2)).rev() {
		let run = &strips[i..i + 3];
		if run.iter().any(|s| s.tex0 != run[0].tex0 || s.uv != WHOLE) { continue; }
		let Some((pixels, palette)) = &run[0].art else { continue };
		let Some(texture) = state.texture(pixels, palette) else { continue };
		if state.shape(&texture) != Some(Shape::Target) { continue; }
		let out = std::array::from_fn(|k| icon(&run[k], texture.clone()));
		strips.drain(i..i + 3);
		return Some(out);
	}
	None
}

fn icon(s: &Strip, texture: super::Arc<super::Texture>) -> Icon {
	Icon { texture, corners: corners(s.xy), uv: s.uv, colour: s.colour }
}

pub(super) fn take(strips: &[Strip], state: &mut State) -> Option<Icon> {
	let s = strips.last()?;
	let texture = s.art.as_ref().and_then(|(pixels, palette)| state.texture(pixels, palette)).unwrap_or_else(|| state.last());
	Some(icon(s, texture))
}

/// Find-out (`RAC3_SIGHT_CHECK=1`, with `RAC3_UI_CUT=0`): what the draw list said beside what the call said.
pub(super) fn compare(field: u64, list: Option<&Icon>, list3: bool, state: &mut State) {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	if !*ON.get_or_init(|| std::env::var_os("RAC3_SIGHT_CHECK").is_some()) { return; }
	let mut strips = crate::retail_ui::sight::of(field);
	let n = strips.len();
	let three = targets(&mut strips, state).is_some();
	let mine = take(&strips, state);
	let say = |i: Option<&Icon>, state: &mut State| i.map(|i| (i.corners, i.uv, i.colour, state.shape(&i.texture).map(|s| s as u8)));
	let (a, b) = (say(list, state), say(mine.as_ref(), state));
	if n > 0 || a.is_some() || list3 {
		eprintln!("sight-check f={field} strips={n} {} three {list3}/{three}\n  list {a:?}\n  call {b:?}", if a == b { "SAME" } else { "DIFFERENT" });
	}
}
