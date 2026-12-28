//! Optional high-resolution prop shape. The draw keeps the currently bound
//! texture keys, per-packet overrides and actor transform. This is render data
//! only. The original class, ordering in the game and collision never change.
use super::detail_key;
use rac_formats::mobies::{MobyClass, Skin};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use crate::viewer::profile::span;
mod fast;
mod prime;

#[derive(Clone, Copy)]
struct Point {
	p: [f32; 3],
	n: [f32; 3],
	uv: [f32; 2],
	s: Skin,
}
#[derive(Clone)]
pub(super) struct Form {
	points: Arc<Vec<Point>>,
	/// Already split, still unlabelled. When present it replaces the points allocation.
	staged: Option<Arc<prime::Buffers>>,
	/// The original face each triangle belongs to (`parse`), then its texture slot (`read_inner`).
	tri: Arc<Vec<Face>>,
	cuts: [usize; 3],
	remove_chrome: bool,
	/// [P83 OWN-PAGE] The share of the triangles whose texture place lies in that of the original face they belong to: 1 = the page has the
	/// original's layout, near 0 = it has one of its own.
	kept: f32,
}
fn sane(v: bool) -> Option<()> {
	v.then_some(())
}
type Face = (u32, [u32; 3]);
fn take<const N: usize>(data: &mut &[u8]) -> Option<[u8; N]> {
	let (h, d) = data.split_at_checked(N)?;
	*data = d;
	h.try_into().ok()
}
fn word(data: &mut &[u8]) -> Option<u32> {
	Some(u32::from_le_bytes(take(data)?))
}
fn read_vec<const N: usize>(data: &mut &[u8], bound: f32) -> Option<[f32; N]> {
	let mut a = [0.; N];
	for v in &mut a {
		*v = f32::from_bits(word(data)?);
		sane(v.is_finite() && v.abs() <= bound)?;
	}
	Some(a)
}
// Figure UVs encode a surface in X and a pigment in Y. The atlas shader
// uses floor(-uv) - 9 for a 38 by 104 table. Only this negative quadrant
// has a larger range than ordinary UVs. Equipment has its own swatches.
pub(super) fn figure_uv([u, v]: [f32; 2]) -> bool {
	(u.abs() <= 45. && v.abs() <= 45.) || (u > -47. && u < -9. && v > -113. && v < -9.)
}
impl Form {
	fn read(c: &MobyClass, path: &Path, id: u64, figure: bool) -> Option<Self> {
		crate::refused::check(path, Self::read_inner(c, path, id, figure), "a model that does not fit the body, or of a wrong form or size: the PS2 model stays")
	}
	fn read_inner(c: &MobyClass, path: &Path, id: u64, figure: bool) -> Option<Self> {
		let cached = {
			let _span = span("form_lookup");
			super::ahead::form(path, id, figure)
		};
		let mut form = match cached {
			Some(f) => f,
			None => Self::parse(c, path, id, figure)?,
		};
		{
			let _span = span("form_cache");
			super::ahead::again(path, id, figure, &form);
		}
		let _span = span("form_bind");
		if let Some(tri) = Arc::get_mut(&mut form.tri) {
			for t in tri { t.0 = c.mesh.faces.get(t.0 as usize)?.0; }
		} else {
			// The shelf retains the unbound slot numbers. Never overwrite them.
			let mut tri = Vec::with_capacity(form.tri.len());
			for &(slot, f) in form.tri.iter() {
				tri.push((c.mesh.faces.get(slot as usize)?.0, f));
			}
			form.tri = Arc::new(tri);
		}
		Some(form)
	}
	pub(super) fn shelf_copy(&self) -> Self {
		if fast::enabled() || self.staged.is_some() { return self.clone(); }
		Self { points: Arc::new((*self.points).clone()), staged: None, tri: Arc::new((*self.tri).clone()), ..*self }
	}
	fn count(&self) -> usize {
		self.staged.as_ref().map_or(self.points.len(), |b| b.len())
	}
	pub(super) fn bytes(&self) -> usize {
		let bytes = self.staged.as_ref().map_or(self.points.len() * size_of::<Point>(), |b| b.bytes());
		bytes + self.tri.len() * size_of::<Face>()
	}
	/// The file taken apart and checked against the body's geometry (which `id` stands for); no texture slots yet.
	pub(super) fn parse(c: &MobyClass, path: &Path, id: u64, figure: bool) -> Option<Self> {
		let read = span("form_read");
		let cached = if figure { super::ahead::gear::figure(path) } else { None };
		let cached = if cached.is_some() {
			cached
		} else {
			let size = crate::slim::size(path).ok()?;
			sane((44..=16_777_216).contains(&size))?;
			if figure { None } else { super::ahead::gear::get(path, size) }
		};
		let fresh;
		let bytes = if let Some(ref b) = cached {
			b.as_slice()
		} else {
			fresh = crate::slim::read(path).ok()?;
			fresh.as_slice()
		};
		drop(read);
		let _span = span("form_parse");
		let data = &mut &bytes[..];
		sane(&take::<8>(data)? == b"DETAIL01" && u64::from_le_bytes(take(data)?) == id)?;
		let n = word(data)? as usize;
		let m = word(data)? as usize;
		let cuts = [word(data)? as usize, word(data)? as usize, word(data)? as usize];
		let extra = word(data)?;
		sane(word(data)? as usize == c.mesh.faces.len())?;
		sane((3..=152_000).contains(&n) && (1..=216_000).contains(&m) && cuts.iter().all(|&x| x <= n))?;
		sane(data.len() == n * 48 + m * 16)?;
		// Long props can extend beyond the usual 32-unit local frame. Only
		// widen the bound for matching source geometry, with room for its rim.
		let extent = c.mesh.positions.iter().flatten().fold(0.0_f32, |r, x| r.max(x.abs()));
		let bound = (extent + 0.125).clamp(32., 64.);
		if fast::enabled() {
			if prime::enabled() && (n < 16384 || !prime::parallel()) {
				let (buffers, tri, kept) = prime::Buffers::parse(c, data, n, bound, figure)?;
				return Some(Self {
					points: Arc::default(), staged: Some(Arc::new(buffers)),
					tri: Arc::new(tri), cuts, remove_chrome: extra & 1 != 0, kept,
				});
			}
			let (points, tri, kept) = fast::parse(c, data, n, bound, figure)?;
			return Some(Self {
				points: Arc::new(points), staged: None, tri: Arc::new(tri), cuts, remove_chrome: extra & 1 != 0, kept,
			});
		}
		let mut points = Vec::with_capacity(n);
		let mut tri = Vec::with_capacity(m);
		for _ in 0..n {
			let p = read_vec(data, bound)?;
			let normal = read_vec(data, 1.005)?;
			let uv = read_vec(data, if figure { 113. } else { 45. })?;
			sane(!figure || figure_uv(uv))?;
			let [a, b, d, _] = take(data)?;
			let joints = [a, b, d];
			let weights = read_vec(data, 1.01)?;
			sane(joints.iter().all(|&x| (x as usize) < c.joints.max(1)) && weights.iter().all(|&x| x >= 0.))?;
			sane((weights.iter().sum::<f32>() - 1.).abs() < 0.02 && dot(normal, normal) > 0.1)?;
			points.push(Point {
				p,
				n: normal,
				uv,
				s: Skin { joints, weights },
			});
		}
		let (mut looked, mut kept) = (0u32, 0u32);
		for _ in 0..m {
			let slot = word(data)?;
			let corners = c.mesh.faces.get(slot as usize)?.1;
			let f = [word(data)?, word(data)?, word(data)?];
			sane(f.iter().all(|&x| (x as usize) < n))?;
			tri.push((slot, f));
			// Swatches (`figure_uv`'s negative table) are no place on a page.
			let at = |k: usize| (f.iter().map(|&v| points[v as usize].uv[k]).sum::<f32>()) / 3.;
			if at(0) > -9. && at(1) > -9. {
				looked += 1;
				kept += u32::from((0..2).all(|k| {
					let of = corners.map(|v| c.mesh.uvs.get(v as usize).map_or(f32::MAX, |u| u[k]));
					let (lo, hi) = of.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
					(lo - 0.04..=hi + 0.04).contains(&at(k))
				}));
			}
		}
		let kept = if looked == 0 { 1. } else { kept as f32 / looked as f32 };
		Some(Self {
			points: Arc::new(points),
			staged: None,
			tri: Arc::new(tri),
			cuts,
			remove_chrome: extra & 1 != 0,
			kept,
		})
	}
	fn base(c: &MobyClass) -> Option<Self> {
		let mut points = Vec::with_capacity(c.mesh.positions.len());
		for (i, &p) in c.mesh.positions.iter().enumerate() {
			let n = *c.normals.get(i)?;
			let uv = *c.mesh.uvs.get(i)?;
			sane(uv[0].abs() < 45.)?;
			points.push(Point {
				p,
				n,
				uv,
				s: *c.skin.get(i)?,
			});
		}
		Some(Self {
			points: Arc::new(points),
			staged: None,
			tri: Arc::new(c.mesh.faces.clone()),
			cuts: [c.colour_start, c.second_last_start, c.last_start],
			remove_chrome: false,
			kept: 1.,
		})
	}
	fn install(self, c: &mut MobyClass, label: f32) {
		let _span = span("form_install");
		if let Some(data) = self.staged {
			prime::Buffers::install(data, c, label);
		} else if fast::enabled() && self.points.len() >= 16384 && prime::parallel() {
			prime::install(c, &self.points, label);
		} else if fast::enabled() {
			fast::install(c, &self.points, label);
		} else {
			c.mesh.positions = self.points.iter().map(|p| p.p).collect();
			c.mesh.normals = self.points.iter().map(|p| p.n).collect();
			c.mesh.uvs = self.points.iter().map(|p| [label + p.uv[0], p.uv[1]]).collect();
			c.skin = self.points.iter().map(|p| p.s).collect();
		}
		c.mesh.faces = Arc::unwrap_or_clone(self.tri);
		c.mesh.strip_phase.clear();
		c.normals.clone_from(&c.mesh.normals);
		[c.colour_start, c.second_last_start, c.last_start] = self.cuts;
		if self.remove_chrome {
			c.metal.clear();
		}
	}
	// Works on new content before a local sculpt is available. Only bend smooth
	// patches within the same rigid chart. Keep positional duplicates together.
	fn split(&mut self) -> Option<()> {
		sane(self.staged.is_none())?;
		let points = Arc::make_mut(&mut self.points);
		let n = points.len();
		let mut edges = BTreeMap::new();
		let mut groups: Vec<_> = (0..n).collect();
		let mut faces = Vec::with_capacity(self.tri.len() * 4);
		for &(slot, [i, j, k]) in self.tri.iter() {
			// A corner in another joint's rest frame must never contribute an
			// intermediate point. Leave the entire hinge in the supplied shape.
			let cp = points.get(i as usize)?.s;
			if points.get(j as usize)?.s != cp || points.get(k as usize)?.s != cp {
				faces.push((slot, [i, j, k]));
				continue;
			}
			let mut half = |a: u32, b: u32| -> Option<u32> {
				let pair = (a.min(b), a.max(b));
				if let Some(q) = edges.get(&pair) {
					return Some(*q);
				}
				let q = points.len() as u32;
				let (a, b) = (pair.0 as usize, pair.1 as usize);
				let p = midpoint(*points.get(a)?, *points.get(b)?)?;
				points.push(p);
				groups.push(groups[a]);
				edges.insert(pair, q);
				Some(q)
			};
			let (a, b, d) = (half(i, j)?, half(j, k)?, half(k, i)?);
			for v in [[i, a, d], [a, j, b], [d, b, k], [a, b, d]] {
				faces.push((slot, v));
			}
		}
		let mut order: Vec<usize> = (0..points.len()).collect();
		order.sort_by_key(|&i| groups[i]);
		let mut inv = vec![0u32; order.len()];
		for (k, &i) in order.iter().enumerate() {
			inv[i] = k as u32;
		}
		self.cuts = self.cuts.map(|cut| order.partition_point(|&i| groups[i] < cut));
		self.points = Arc::new(order.iter().map(|&i| self.points[i]).collect());
		self.tri = Arc::new(faces
			.into_iter()
			.map(|(slot, f): Face| (slot, f.map(|i| inv[i as usize])))
			.collect());
		Some(())
	}
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn midpoint(a: Point, b: Point) -> Option<Point> {
	let mut p = std::array::from_fn(|i| (a.p[i] + b.p[i]) * 0.5);
	let uv = std::array::from_fn(|i| (a.uv[i] + b.uv[i]) * 0.5);
	let mut n = std::array::from_fn(|i| a.n[i] + b.n[i]);
	let l = dot(n, n).sqrt();
	n = if l < 0.0001 { a.n } else { n.map(|v| v / l) };
	let mut s = Skin {
		weights: [0.; 3],
		joints: [0; 3],
	};
	for bind in [a.s, b.s] {
		for (j, w) in bind.joints.into_iter().zip(bind.weights) {
			if w <= 0. {
				continue;
			}
			let k = (0..3).find(|&k| s.weights[k] == 0. || s.joints[k] == j)?;
			s.weights[k] += 0.5 * w;
			s.joints[k] = j;
		}
	}
	if a.s == b.s && dot(a.n, b.n) > 0.49 {
		let d = std::array::from_fn(|k| b.p[k] - a.p[k]);
		let (aa, bb) = (dot(a.n, d), dot(b.n, d));
		for k in 0..3 {
			p[k] += (b.n[k] * bb - a.n[k] * aa) * 0.10;
		}
	}
	Some(Point { p, uv, n, s })
}
/// Entry for a pack-selected, already decoded prop. Selection and game facts
/// belong to the caller. A broken or missing optional file never blocks play.
pub fn equipment(c: &mut MobyClass) -> bool {
    for (path,id,figure) in equipment_files(c) {
        if let Some(form)=Form::read(c,&path,id,figure) {
            form.install(c,1024.);
            let tier=path.parent().and_then(|p|p.file_name()).unwrap_or_default().to_string_lossy();
            eprintln!("P5 equipment {id:016x} {tier}");
            return true;
        }
    }
    false
}
pub(super) fn equipment_tiers(quality: u32) -> [&'static str; 2] {
    if quality>=3 {["close","play"]} else {["play","close"]}
}
/// The files that can stand for this prop, the first choice first (path, id, no figure).
pub(super) fn equipment_files(c: &MobyClass) -> Vec<(std::path::PathBuf, u64, bool)> {
    use std::sync::OnceLock;
    use std::collections::HashSet;
    static IDS: OnceLock<HashSet<u64>> = OnceLock::new();
    let none=Vec::new();
    let Some(profile)=super::profile() else { return none };
    if c.mesh.faces.is_empty() || c.mesh.lit.is_some() || !c.flat.is_empty() || !c.mesh.colours.is_empty() {return none}
    let root=profile.dir.join("detail");
    let keys=IDS.get_or_init(|| std::fs::read_to_string(root.join("keys.tsv")).unwrap_or_default()
        .lines().filter_map(|s|u64::from_str_radix(s.split_whitespace().next()?,16).ok()).collect());
    if keys.is_empty(){return none}
    let id=detail_key::key(c);
    if !keys.contains(&id){return none}
    let choices=equipment_tiers(profile.quality);
    choices.map(|tier|(root.join(tier).join(format!("{id:016x}.mesh")),id,false)).into()
}

/// Rigid scenery may still sit on a moving platform. The source key,
/// joint count and complete rest frame must agree before the mesh changes.
pub(super) fn rigid(c: &mut MobyClass, path: &Path, id: u64, name: &str) -> Option<()> {
	sane(c.joints <= 1 && c.metal.is_empty() && c.flat.is_empty())?;
	let form = Form::read(c, path, id, false)?;
	sane(form.cuts == [form.count(); 3] && form.count() <= 24000)?;
	if let Some(data) = &form.staged {
		sane(data.rigid())?;
	} else {
		for v in form.points.iter() {
			sane(v.s.joints == [0; 3] && v.s.weights == [1., 0., 0.])?;
		}
	}
	form.install(c, 0.);
	c.mesh.name = name.to_string();
	Some(())
}

pub fn refine(c: &mut MobyClass) {
	let Some(profile) = super::profile() else { return };
	let Some(cfg) = &profile.action else { return };
	if cfg.detail == 0 || c.mesh.faces.is_empty() || !c.mesh.colours.is_empty() || c.mesh.lit.is_some() || !c.flat.is_empty() {
		return;
	}
	let id = detail_key::key(c);
	let home = || profile.dir.join("detail");
	let choices = if profile.quality >= 3 {
		["close", "play"]
	} else {
		["play", "close"]
	};
	let n = c.mesh.positions.len();
	let f = c.mesh.faces.len();
	for choice in choices {
		let path = home().join(choice).join(format!("{id:016x}.mesh"));
		if let Some(form) = Form::read(c, &path, id, false) {
			eprintln!(
				"studio: detail {id:016x} {choice} {n} -> {} vertices, {f} -> {} triangles",
				form.count(),
				form.tri.len()
			);
			form.install(c, 1024.);
			return;
		}
	}
	if f > 4000 || n > 6000 {
		return;
	}
	let Some(mut form) = Form::base(c) else { return };
	for _ in 0..cfg.detail.min(2) {
		if form.split().is_none() {
			return;
		}
	}
	eprintln!(
		"studio: detail {id:016x} curved {n} -> {} vertices, {f} -> {} triangles",
		form.count(),
		form.tri.len()
	);
	form.install(c, 1024.);
}

/// A cinematic mesh can only replace matching draw geometry. Each triangle
/// still resolves to its parent's active material, including color overrides.
/// The second value: `Form::kept`.
pub(super) fn shape(base: &MobyClass, path: &Path, id: u64, label: f32) -> Option<(MobyClass, f32)> {
	let form = Form::read(base, path, id, true)?;
	let kept = form.kept;
	let mut result = if prime::enabled() { prime::shell(base, form.remove_chrome) } else { base.clone() };
	form.install(&mut result, label);
	Some((result, kept))
}
