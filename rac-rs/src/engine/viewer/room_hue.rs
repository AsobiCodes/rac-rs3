//! Rooms whose light has another colour than on the console (`Looks::room_hue`). The lamps of the new scenery were tinted after the glowing
//! things in them and their light, bounced from wall to wall, dyed whole rooms (green plants and grey steel turquoise, cream tables green),
//! while the disc paints the same rooms in nearly white light. In the boxes of the pack the lamps and the baked room light turn toward the
//! disc's colour; what glows keeps its own. Brightness of the lamps stays, the baked light takes the factor of the box.
//! RAC_TUNE room_hue: 0 = off, else (default 1, seen on S35) a factor on the share of the box.
type V3 = [f32; 3];
/// A room: low and high corner, the disc's light (any brightness), how much of the colour turns (0..1), factor on the baked light.
pub struct Room { pub low: V3, pub high: V3, pub light: V3, pub share: f32, pub gain: f32 }
/// The change fades over this way outside the box (metres).
const EDGE: f32 = 2.;
const LUM: V3 = [0.238, 0.687, 0.075];

fn tune() -> f32 { crate::devtune::f32("room_hue", 1.).clamp(0., 2.) }
fn rooms(level: usize) -> &'static [Room] { if tune() > 0. { (crate::looks::get().room_hue)(level) } else { &[] } }
fn lum(c: V3) -> f32 { (0..3).map(|k| c[k] * LUM[k]).sum() }
impl Room {
	/// 1 in the box, 0 from `EDGE` on.
	fn weight(&self, p: V3) -> f32 {
		let off = (0..3).map(|k| (self.low[k] - p[k]).max(p[k] - self.high[k]).max(0.).powi(2)).sum::<f32>().sqrt();
		(1. - off / EDGE).max(0.)
	}
	fn turn(&self, c: V3, w: f32) -> V3 {
		let (y, l) = (lum(c), lum(self.light).max(1e-6));
		let s = (self.share * tune()).clamp(0., 1.) * w;
		std::array::from_fn(|k| c[k] + (y * self.light[k] / l - c[k]) * s)
	}
	/// One point of the baked light, stored as the square root of the light.
	fn dye(&self, t: &mut [u8], w: f32) {
		let c = self.turn([t[0], t[1], t[2]].map(|c| (f32::from(c) / 255.).powi(2)), w);
		let gain = 1. + (self.gain * crate::devtune::f32("room_gain", 1.) - 1.) * w;
		for j in 0..3 { t[j] = ((c[j].max(0.) * gain).sqrt().min(1.) * 255. + 0.5) as u8; }
	}
}

/// One lamp's colour.
pub(crate) fn lamp(level: usize, at: V3, rgb: V3) -> V3 { rooms(level).iter().fold(rgb, |c, r| { let w = r.weight(at); if w > 0. { r.turn(c, w) } else { c } }) }
pub(crate) fn any(level: usize) -> bool { !rooms(level).is_empty() }

/// The baked light. `lights` = the map's light table (it holds the volume's place), `bytes` = the volume with its header.
pub(crate) fn volume(level: usize, lights: &[u8], bytes: &mut [u8]) {
	let rooms = rooms(level);
	if rooms.is_empty() || bytes.len() < 32 { return; }
	let row = |i: usize| -> [f32; 4] { std::array::from_fn(|k| lights.get(16 * i + 4 * k..16 * i + 4 * k + 4).map_or(0., |b| f32::from_le_bytes(b.try_into().unwrap()))) };
	let (a, b, shape) = (row(1024), row(1025), row(1026));
	let head: [usize; 3] = std::array::from_fn(|k| u32::from_le_bytes(bytes[4 * k..4 * k + 4].try_into().unwrap()) as usize);
	if shape[3] < 0. { dense(level, rooms, row(1037), row(1039), head, bytes); return; }
	let bricks = [shape[0] as usize, shape[1] as usize, shape[2] as usize];
	if a[3] <= 0. || bricks.contains(&0) || bricks[0] * 8 != head[0] || bricks[1] * 8 != head[1] || bricks[2] * 40 != head[2] {
		eprintln!("room hue: map {level}: the room light has another form, left as it is");
		return;
	}
	let size = [b[0] as usize, b[1] as usize, b[2] as usize];
	if size.contains(&0) { return; } // a damaged table
	let step = a[3] / 6.;
	let mut n = 0usize;
	for r in rooms {
		let to = |k: usize, v: f32| ((v - a[k]) / a[3]).floor().clamp(0., size[k] as f32 - 1.) as usize;
		for z in to(2, r.low[2] - EDGE)..=to(2, r.high[2] + EDGE) { for y in to(1, r.low[1] - EDGE)..=to(1, r.high[1] + EDGE) { for x in to(0, r.low[0] - EDGE)..=to(0, r.high[0] + EDGE) {
			let Some(id) = (row(b[3] as usize + x + size[0] * (y + z * size[1]))[2] as usize).checked_sub(1).filter(|&i| i < bricks[0] * bricks[1] * bricks[2]) else { continue };
			let at = [id % bricks[0], id / bricks[0] % bricks[1], id / (bricks[0] * bricks[1])];
			// The outer points of a brick are its neighbours': the place decides, so both stay equal.
			for w in 0..8usize { for v in 0..8usize { for u in 0..8usize {
				let p: V3 = std::array::from_fn(|k| a[k] + (([x, y, z][k] * 6 + [u, v, w][k]) as f32 - 0.5) * step);
				let k = r.weight(p);
				if k <= 0. { continue; }
				let i = 16 + 4 * ((at[0] * 8 + u) + head[0] * ((at[1] * 8 + v) + head[1] * (at[2] * 8 + w)));
				let Some(t) = bytes.get_mut(i..i + 3) else { continue };
				r.dye(t, k);
				n += 1;
			} } }
		} } }
	}
	eprintln!("room hue: map {level}: {n} points of the room light in the disc's colour");
}

/// The other form (host light.wgsl `probe`): one even grid over the whole map, five blocks one behind the other, the colour in the first.
fn dense(level: usize, rooms: &[Room], low: [f32; 4], long: [f32; 4], head: [usize; 3], bytes: &mut [u8]) {
	let size = [head[0], head[1], head[2] / 5];
	if size.contains(&0) || long[..3].iter().any(|v| *v <= 0.) { return; }
	let mut n = 0usize;
	for r in rooms {
		let to = |k: usize, v: f32| ((v - low[k]) / long[k] * size[k] as f32).floor().clamp(0., size[k] as f32 - 1.) as usize;
		for z in to(2, r.low[2] - EDGE)..=to(2, r.high[2] + EDGE) { for y in to(1, r.low[1] - EDGE)..=to(1, r.high[1] + EDGE) { for x in to(0, r.low[0] - EDGE)..=to(0, r.high[0] + EDGE) {
			let k = r.weight(std::array::from_fn(|k| low[k] + ([x, y, z][k] as f32 + 0.5) / size[k] as f32 * long[k]));
			let i = 16 + 4 * (x + head[0] * (y + head[1] * z));
			if k > 0. && let Some(t) = bytes.get_mut(i..i + 3) { r.dye(t, k); n += 1; }
		} } }
	}
	eprintln!("room hue: map {level}: {n} points of the room light in the disc's colour (even grid)");
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn a_green_lamp_turns_white_and_keeps_its_brightness() {
		let r = Room { low: [0.; 3], high: [4.; 3], light: [1.; 3], share: 1., gain: 1. };
		let c = r.turn([0.55, 0.84, 0.59], r.weight([1.; 3]));
		assert!((lum(c) - lum([0.55, 0.84, 0.59])).abs() < 1e-4 && (c[0] - c[1]).abs() < 1e-4);
		assert_eq!(r.weight([7., 1., 1.]), 0.);
	}
}
