//! Optional local four-control fibre asset. The matching garment supplies
//! attachment space. No per-strand geometry goes through the actor allocator.
use rac_formats::mobies::Skin;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

struct Spec {
	path: PathBuf,
	joint: usize,
	bindings: Vec<(usize, u32)>,
}
fn spec() -> Option<&'static Spec> {
	static SPEC: OnceLock<Option<Spec>> = OnceLock::new();
	SPEC.get_or_init(|| {
		let path = match std::env::var_os("RAC_PORTRAIT_COAT") {
			Some(p) if p.is_empty() => return None,
			Some(p) => PathBuf::from(p),
			None => PathBuf::from(std::env::var_os("RAC_STUDIO_DIR")?).join("fullcoat.bin"),
		};
		let contents = std::fs::read_to_string(path.with_extension("bind")).ok()?;
		let mut lines = contents.lines();
		let joint = lines.next()?.parse::<u8>().ok()? as usize;
		let mut bindings = Vec::new();
		for line in lines {
			let (size, crc) = line.trim().split_once(' ')?;
			bindings.push((size.parse().ok()?, u32::from_str_radix(crc.trim(), 16).ok()?));
		}
		if bindings.is_empty() || !crate::slim::is_file(&path) { return None }
		Some(Spec { path, joint, bindings })
	}).as_ref()
}

pub(crate) fn enabled() -> bool { spec().is_some() }

pub(crate) struct Coat {
	pub rows: Vec<[f32; 24]>,
	pub head: usize,
	pub joint: usize,
	pub tail: Vec<Skin>,
}

impl Coat {
	pub(crate) fn matches(&self, count: usize) -> bool {
		spec().is_some_and(|s| s.bindings.iter().any(|&(n, _)| n == count))
	}

	pub(crate) fn load() -> Option<Self> {
		let s = spec()?;
		// The installer may have compacted this asset into a .rz file.
		if crate::slim::size(&s.path).ok()? > 16 + 96 * 900_000 + 16 * 100_000 { return None }
		let mut f = std::io::Cursor::new(crate::slim::read(&s.path).ok()?);
		let mut magic = [0; 8];
		f.read_exact(&mut magic).ok()?;
		if &magic != b"FURS0001" { return None }
		let mut words = [0u32; 2];
		f.read_exact(bytemuck::cast_slice_mut(&mut words)).ok()?;
		let [head, count] = words.map(|w| u32::from_le(w) as usize);
		if head == 0 || head > 800_000 || count > 100_000 { return None }
		let bytes = 16 + 96 * (head + count) + 16 * count;
		if f.get_ref().len() != bytes { return None }
		let mut rows = vec![[0.0f32; 24]; head + count];
		f.read_exact(bytemuck::cast_slice_mut(&mut rows)).ok()?;
		if !cfg!(target_endian = "little") { return None }
		if rows.iter().any(|r| r[3] <= 0. || r[3] > 1. || r.iter().any(|x| !x.is_finite() || x.abs() > 1024.)) { return None }
		let mut tail = Vec::with_capacity(count);
		for _ in 0..count {
			let mut raw = [0u8; 4];
			let mut weights = [0.0f32; 3];
			f.read_exact(&mut raw).ok()?;
			f.read_exact(bytemuck::cast_slice_mut(&mut weights)).ok()?;
			if weights.iter().any(|x| !(0.0..=1.0).contains(x)) || (weights.iter().sum::<f32>() - 1.).abs() > 0.001 {
				return None;
			}
			tail.push(Skin { joints: [raw[0], raw[1], raw[2]], weights });
		}
		eprintln!("portrait coat: loaded {head} head and {count} tail curves");
		Some(Self { rows, head, joint: s.joint, tail })
	}

	/// Apply the same blend to all four controls. Quantise the root once
	/// to match the menu skin, keeping sub-pixel curvature within the strand.
	pub(crate) fn tail_rows(&self, mats: &[[f32; 12]], unit: f32) -> Option<Vec<[f32; 24]>> {
		let mut posed = self.rows[self.head..].to_vec();
		for (v, s) in posed.iter_mut().zip(&self.tail) {
			let mut basis = [0.; 12];
			for (&j, &w) in s.joints.iter().zip(&s.weights) {
				if w > 0. {
					for (out, x) in basis.iter_mut().zip(mats.get(j as usize)?) { *out += w * x }
				}
			}
			for i in [0, 4, 8, 12, 20] {
				let xyz = [v[i], v[i + 1], v[i + 2]];
				for (k, m) in basis.chunks_exact(4).enumerate() {
					v[i + k] = m[0]*xyz[0] + m[1]*xyz[1] + m[2]*xyz[2] + if i == 20 { 0. } else { m[3] };
				}
			}
			if unit > 0. {
				let root = rac_formats::anim::vu0_quantise([v[0],v[1],v[2]], unit);
				for k in 0..3 {
					let delta = root[k] - v[k];
					for i in [0, 4, 8, 12] { v[i+k] += delta; }
				}
			}
		}
		Some(posed)
	}
}

// The render thread publishes a pose only after accepting the same body's
// geometry for this frame. Clear on every new scene or cast list.
type Pose = Arc<Vec<[f32; 12]>>;
thread_local! {
	static CURRENT: std::cell::RefCell<Option<(usize, Pose)>> = const { std::cell::RefCell::new(None) };
}
pub(crate) fn reset() {
	if enabled() { CURRENT.with(|p| *p.borrow_mut() = None); }
}
pub(crate) fn offer(slot: usize, n: usize, crc: u32, rows: &[[f32;20]]) {
	let Some(s) = spec() else { return };
	if rows.len() <= s.joint || !s.bindings.contains(&(n, crc)) { return }
	let pose = rows.iter().map(|r| std::array::from_fn(|i| r[i])).collect();
	CURRENT.with(|p| *p.borrow_mut() = Some((slot, Arc::new(pose))));
}
pub(crate) fn retain(visible: &[usize]) {
	if enabled() {
		CURRENT.with(|p| {
			let mut pose = p.borrow_mut();
			if pose.as_ref().is_some_and(|(slot, _)| !visible.contains(slot)) { *pose = None }
		});
	}
}
pub(crate) fn world_pose() -> Option<Pose> {
	CURRENT.with(|p| p.borrow().as_ref().map(|(_, m)| m.clone()))
}
