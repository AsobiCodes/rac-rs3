//! [PC] Still water in a built basin (`Liquid::ShallowWater`, `STILL_SLOT`; opaque basins and moats: `STILL_DEEP_SLOT`). The game lays a dark flat
//! sheet and a stretched light picture over the bed; drawn anew the sheet hid the bed on some views and showed a second, older picture of
//! it on others. A shallow pool's own layers are left out here: the scene behind it is the lit bed, still_pool.wgsl colours it by the way
//! the light goes through the water. An opaque one keeps the game's layers (they are its colour) and gets the same waves and reflection.
//! Pictures: `water\pool_net.png` (16 fields of the light net) and `water\pool_waves.png` (slopes, height) beside the exe or in `data`.
//! `RAC_TUNE still_pool=0` = as before.
use crate::prims::WorldQuad;
use std::path::PathBuf;
use wgpu::{util::DeviceExt, *};

const N: usize = 512;
const LAYERS: usize = 5;

pub(in crate::viewer) fn on() -> bool {
	crate::looks::get().advanced_liquids && crate::devtune::f32("still_pool", 1.0) > 0.5
}

/// The still pools of a frame's water quads: every quad on the same place as one is a layer of it.
pub(in crate::viewer) struct Basins(Vec<[f32; 5]>);

fn place(q: &WorldQuad) -> [f32; 5] {
	let (mut lo, mut hi, mut z) = ([f32::MAX; 2], [f32::MIN; 2], f32::MIN);
	for p in &q.pos {
		for k in 0..2 {
			lo[k] = lo[k].min(p[k]);
			hi[k] = hi[k].max(p[k]);
		}
		z = z.max(p[2]);
	}
	[lo[0], lo[1], hi[0], hi[1], z]
}

/// The pools (`place`) that take the still look with the eye at height `eye`: each by its own height (`own`), else all or none.
fn kept(mut b: Vec<[f32; 5]>, eye: f32, own: bool) -> Vec<[f32; 5]> {
	let above = |p: &[f32; 5]| eye > p[4] + 0.02;
	if own {
		b.retain(above);
	} else if !b.iter().all(above) {
		b.clear();
	}
	b
}

impl Basins {
	/// `is` = this quad is the base layer of a still pool. None with nothing to leave out. A pool the eye is under is left out of the
	/// list (the look from below keeps the game's picture). `RAC_TUNE pool_own=0`: the eye under ONE of them drops them all, as before
	/// (a high pool out of view then took the look off every lower one and had the level drawn twice more for them).
	pub(in crate::viewer) fn of(quads: &[WorldQuad], eye: [f32; 3], is: impl Fn(&WorldQuad) -> bool) -> Option<Basins> {
		let b = kept(quads.iter().filter(|q| is(q)).map(place).collect(), eye[2], crate::devtune::f32("pool_own", 1.0) > 0.5);
		(!b.is_empty()).then_some(Basins(b))
	}

	/// The water runs (quads) cut where a kept pool meets a quad of none (`still` by quad): each run is all the one or all the other.
	pub(in crate::viewer) fn cut<K: Copy>(runs: Vec<(std::ops::Range<usize>, K)>, still: &[bool]) -> Vec<(std::ops::Range<usize>, K)> {
		let mut out = Vec::with_capacity(runs.len());
		for (r, k) in runs {
			let mut from = r.start;
			for q in r.start + 1..=r.end {
				if q == r.end || still.get(q) != still.get(q - 1) {
					out.push((from..q, k));
					from = q;
				}
			}
		}
		out
	}

	pub(in crate::viewer) fn layer(&self, q: &WorldQuad) -> bool {
		let p = place(q);
		self.0.iter().any(|b| (0..4).all(|k| (b[k] - p[k]).abs() < 0.03) && (b[4] - p[4]).abs() < 0.15)
	}
}

pub(super) fn layout() -> BindGroupLayoutEntry {
	BindGroupLayoutEntry {
		binding: 17,
		visibility: ShaderStages::FRAGMENT,
		ty: BindingType::Texture { sample_type: TextureSampleType::Float { filterable: true }, view_dimension: TextureViewDimension::D2Array, multisampled: false },
		count: None,
	}
}

fn picture(name: &str, built_in: &[u8], size: usize) -> Vec<u8> {
	let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default();
	let tries: [PathBuf; 2] = [exe.join("water").join(name), exe.join("data").join("water").join(name)];
	let good = |b: &[u8]| crate::texpack::png::load(b).ok().filter(|i| (i.w as usize, i.h as usize) == (size, size)).and_then(|mut i| i.levels.pop());
	tries.iter().filter_map(|p| std::fs::read(p).ok()).find_map(|b| good(&b)).or_else(|| good(built_in)).unwrap_or_else(|| vec![128; size * size * 4])
}

/// The five layers with their smaller steps, layer by layer.
fn pixels() -> Vec<u8> {
	let net = picture("pool_net.png", include_bytes!("still/pool_net.png"), 4 * N);
	let waves = picture("pool_waves.png", include_bytes!("still/pool_waves.png"), N);
	let mut out = Vec::new();
	for l in 0..LAYERS {
		let mut cur = vec![0u8; N * N * 4];
		for y in 0..N {
			for x in 0..N {
				for c in 0..4 {
					cur[4 * (y * N + x) + c] = if l == 4 { waves[4 * (y * N + x) + c] } else { net[4 * ((l * N + y) * 4 * N + c * N + x)] };
				}
			}
		}
		let mut n = N;
		loop {
			out.extend_from_slice(&cur);
			if n == 1 {
				break;
			}
			let h = n / 2;
			let mut next = vec![0u8; h * h * 4];
			for y in 0..h {
				for x in 0..h {
					for c in 0..4 {
						let v = |dx: usize, dy: usize| cur[4 * ((2 * y + dy) * n + 2 * x + dx) + c] as u32;
						next[4 * (y * h + x) + c] = ((v(0, 0) + v(1, 0) + v(0, 1) + v(1, 1) + 2) / 4) as u8;
					}
				}
			}
			(cur, n) = (next, h);
		}
	}
	out
}

pub(super) fn art(device: &Device, queue: &Queue) -> TextureView {
	let desc = TextureDescriptor {
		label: Some("still pool net and waves"),
		size: Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: LAYERS as u32 },
		mip_level_count: 10,
		sample_count: 1,
		dimension: TextureDimension::D2,
		format: TextureFormat::Rgba8Unorm,
		usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
		view_formats: &[],
	};
	device.create_texture_with_data(queue, &desc, util::TextureDataOrder::LayerMajor, &pixels()).create_view(&TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..Default::default() })
}

/// The pool's text into the finished water program (`currents::shade`): the branch, the functions, the sharp ray where rays are there.
pub(super) fn shade(src: &mut String) {
	let text = include_str!("still_pool.wgsl").replace("\r\n", "\n");
	let text = if src.contains("fn liq_trace(") { text.replace("//POOLRAY ", "") } else { text };
	*src = src.replacen("//STILLPOOL", "if (fw < -7.5) { return finish(c, still_pool(p, view, dist, fp, uv0, w.flows[slot].xyz, fw < -8.5), false); }", 1);
	src.push('\n');
	src.push_str(&text);
}

#[cfg(test)]
mod tests {
	use super::{kept, Basins};

	/// Map 8, save 0068: pools at 338.4, 341.3, 345.4 and 348.6, the eye at 347.6. The highest one is out of view and above the eye.
	#[test]
	fn a_pool_is_still_by_its_own_height() {
		let pools = || [338.4, 341.3, 345.4, 348.6].map(|z| [z, 0.0, z + 9.0, 20.0, z]).to_vec();
		let z = |b: Vec<[f32; 5]>| b.iter().map(|p| p[4]).collect::<Vec<_>>();
		assert_eq!(z(kept(pools(), 347.6, true)), vec![338.4, 341.3, 345.4]);
		assert!(kept(pools(), 347.6, false).is_empty(), "before: one pool over the eye took the look off all");
		for own in [false, true] {
			assert_eq!(kept(pools(), 349.0, own).len(), 4, "from above every pool, both ways the same");
			assert!(kept(pools(), 338.0, own).is_empty(), "from below every pool too");
			assert!(kept(Vec::new(), 0.0, own).is_empty());
		}
	}

	#[test]
	fn a_run_is_cut_where_a_kept_pool_ends() {
		let still = [true, true, false, false, true, true];
		assert_eq!(Basins::cut(vec![(0..4, 'a'), (4..6, 'b')], &still), vec![(0..2, 'a'), (2..4, 'a'), (4..6, 'b')]);
		assert_eq!(Basins::cut(vec![(1..5, 'a')], &[true; 6]), vec![(1..5, 'a')]);
		assert!(Basins::cut(Vec::<(std::ops::Range<usize>, char)>::new(), &still).is_empty());
	}
}
