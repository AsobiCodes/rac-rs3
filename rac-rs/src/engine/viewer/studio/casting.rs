//! Optional high-resolution rest poses. The pack supplies render-only aliases
//! for its instance keys. Texture streaming and simulation always see the owners.
//! Only foreground draws reserve more GPU slots. Distant copies use the same
//! material and their lightweight authored silhouettes.
use super::{detail, detail_key};
mod places;
use rac_formats::mobies::MobyClass;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct Library {
	dir: PathBuf,
	styles: HashMap<u64, u32>,
	rigid: HashMap<u64, &'static str>,
    overlay:Option<PathBuf>,
    approved:HashSet<u64>,
	maximum: usize,
	budget: usize,
}
impl Library {
	/// The file of the detailed body `id` (this body's variant and owner by the name of its mesh).
	fn form_path(&self, id: u64, base: &MobyClass) -> Option<PathBuf> {
		let file = format!("{id:016x}.mesh");
		let variant = base.mesh.name.strip_prefix("studio-variant/")
			.and_then(|s| u16::from_str_radix(s, 16).ok());
		let parent = base.mesh.name.strip_prefix("p5-parent/").and_then(|s|u64::from_str_radix(s,16).ok());
		let path = variant.map(|v| self.dir.join("variants").join(format!("{v:04x}")).join(&file))
			.filter(|p| crate::slim::is_file(p)).unwrap_or_else(|| self.dir.join(&file));
        // One detachable is shared between accepted and withheld parents. No unqualified override.
        let path = if id==0xe5865b156c83f68b && self.dir.parent()?.join("by_parent").is_dir() {
            self.dir.parent()?.join("by_parent").join(format!("{:016x}",parent?)).join(self.dir.file_name()?).join(format!("{id:016x}.mesh"))
        } else {path};
        let path=if let Some(dir)=self.overlay.as_ref().filter(|_|self.approved.contains(&id)){
            let variant_file=variant.map(|v|dir.join("variants").join(format!("{v:04x}")).join(&file));
            let attachment=parent.map(|h|dir.join("by_parent").join(format!("{h:016x}")).join(&file));
            variant_file.into_iter().chain(attachment).find(|p|crate::slim::is_file(p)).unwrap_or_else(||dir.join(&file))
        }else{path};
		Some(path)
	}
}
/// For ahead.rs: the file `make` would read for this body.
pub(super) fn form_file(base: &MobyClass) -> Option<(PathBuf, u64, bool)> {
	let lib = &super::profile()?.forms;
	if lib.styles.is_empty() || base.mesh.faces.is_empty() {
		return None;
	}
	let id = detail_key::key(base);
	lib.styles.get(&id)?;
	Some((lib.form_path(id, base)?, id, true))
}
impl Library {
	pub fn read(root: &Path, grade: u32) -> Self {
		super::ahead::gear::start(root, detail::equipment_tiers(grade));
		let mut out = Self::default();
		let dir = root.join("figures");
		let small = grade < 3;
		out.dir = dir.join(if small { "play" } else { "close" });
        out.overlay=crate::texpack::mods::studio_overlay().map(|p|p.join("figures").join(if small{"play"}else{"close"}));
        for (dir,extra) in std::iter::once((&out.dir,false)).chain(out.overlay.iter().map(|p|(p,true))){
            // [P83] Lists beside `index.tsv` (index_*.tsv) are read too.
            let mut lists=vec![dir.join("index.tsv")];
            if extra {lists.extend(std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e|e.path())
                .filter(|p|p.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.starts_with("index_")&&n.ends_with(".tsv"))));}
            let text:String=lists.iter().filter_map(|p|std::fs::read_to_string(p).ok()).map(|t|t+"\n").collect();
            for row in text.lines(){
                let mut cols=row.trim_start_matches('\u{feff}').split_ascii_whitespace();
                let Some(id)=cols.next().and_then(|v|u64::from_str_radix(v,16).ok()) else {continue};
                let Some(style)=cols.nth(1).and_then(|v|v.parse().ok()).filter(|n|(32..=38).contains(n)) else {continue};
                out.styles.insert(id,style);
                if extra {out.approved.insert(id);}
            }
        }
		if let Ok(rows) = std::fs::read_to_string(out.dir.join("rigid/index.tsv")) {
			for row in rows.lines() {
				let Some((key, kind)) = row.split_once('\t') else { continue };
				let Ok(id) = u64::from_str_radix(key, 16) else { continue };
				let finish = match kind {
					"glacier" => "rigid/glacier",
					"powder" => "rigid/powder",
					"machined" => "rigid/machined",
					_ => continue,
				};
				out.rigid.insert(id, finish);
			}
		}
		// [P83] The fullest scene known (Phoenix bridge, save 0051) wants 200,000 for 8 bodies; before: 154,000 / 695,000.
		// RAC_TUNE cast_pool / cast_budget: vertices kept on the card / drawn in one frame.
		out.maximum = crate::devtune::f32("cast_pool", if small { 2_200_000. } else { 2_600_000. }) as usize;
		out.budget = crate::devtune::f32("cast_budget", if small { 900_000. } else { 1_000_000. }) as usize;
		eprintln!(
			"studio: {} character and scenery forms at {}",
			out.styles.len(),
			out.dir.display()
		);
		out
	}
}

pub(super) struct Hull {
	pub(super) samples: Vec<usize>,
	pub(super) faces: Vec<(u32, [u32; 3])>,
}
fn word(bytes: &mut &[u8]) -> Option<u32> {
	let (h, rest) = bytes.split_at_checked(4)?;
	*bytes = rest;
	Some(u32::from_le_bytes(h.try_into().ok()?))
}
impl Hull {
	fn read(path: &Path, points: usize, faces: usize) -> Option<std::sync::Arc<Self>> {
		let read = crate::viewer::profile::span("hull_read");
		let src = if let Some(hull) = super::ahead::gear::hull(path, points, faces) {
			// A verified stamp already includes the installed size. The
			// original level and step shelves keep priority and accounting.
			let Some(bytes) = super::ahead::take_hull(path) else { return Some(hull) };
			bytes
		} else {
			super::ahead::file(path)?
		};
		drop(read);
		let _parse = crate::viewer::profile::span("hull_parse");
		Self::parse(&src, points, faces).map(std::sync::Arc::new)
	}

	pub(super) fn parse(src: &[u8], points: usize, faces: usize) -> Option<Self> {
		let mut b = src.strip_prefix(b"SHADOW01")?;
		let n = word(&mut b)? as usize;
		if n > points || n < 3 || word(&mut b)? as usize != faces || b.len() != 4 * n + 12 * faces {
			return None;
		}
		let mut corners = Vec::with_capacity(n);
		for _ in 0..n {
			let id = word(&mut b)? as usize;
			if id >= points {
				return None;
			}
			corners.push(id);
		}
		let mut tris = Vec::with_capacity(faces);
		for _ in 0..faces {
			let t = [word(&mut b)?, word(&mut b)?, word(&mut b)?];
			if t.iter().any(|&v| v as usize >= n) {
				return None;
			}
			tris.push((0, t));
		}
		Some(Self {
			samples: corners,
			faces: tris,
		})
	}
}
#[derive(Clone)]
struct Template {
	/// Which body it is (for the log).
	id: u64,
	points: usize,
	radius: f32,
	hull: std::sync::Arc<Hull>,
	/// [P83 OWN-PAGE] Its page has another layout than the PS2 mesh's.
	own: bool,
	/// [P83 PAGE-WAIT] Its pages are not decoded yet: the PS2 body is drawn meanwhile (`hold`).
	wait: bool,
	/// [P89 PAINT] No page for the game's texture as it is now: the PS2 body is drawn.
	bare: bool,
}
#[derive(Default)]
pub struct Casting {
	shapes: HashMap<u32, Template>,
	places: places::Places,
	old: places::Old,
	near: HashSet<(u32, u32)>,
	/// [P83] The last told (detailed, wanted, vertices, vertices without a place) and the number of lines.
	told: ((usize, usize, usize, usize), u32),
}
pub struct Instance {
	pub alias: u32,
	pub id: u32,
	pub position: [f32; 3],
	pub scale: f32,
}
impl Casting {
	/// Only templates cross the thread boundary. Places and hysteresis stay live.
	pub fn templates(&self) -> Self {
		Self { shapes: self.shapes.clone(), ..Self::default() }
	}

	pub fn template_bytes(&self) -> usize {
		self.shapes.capacity() * 256
	}

	pub fn forget_template(&mut self, alias: u32) { self.shapes.remove(&alias); }

	pub fn swap_templates(&mut self, other: &mut Self) {
		std::mem::swap(&mut self.shapes, &mut other.shapes);
	}

	/// Preview the same ranking without touching live places. A possible eviction
	/// needs the actual idle history and goes through aim on the window.
	pub fn preview(&mut self, live: &Self, level: usize, film: bool, eye: Option<[f32; 3]>,
		anchor: [f32; 3], items: impl Iterator<Item = Instance>) -> bool {
		self.near.clear();
		if self.shapes.is_empty() { return true }
		let Some(profile) = super::profile() else { return true };
		if !profile.presets.get(&level).is_some_and(|p| p.family != 2 && !p.match_keys.is_empty()) {
			return true;
		}
		let film = eye.is_some() && film && crate::devtune::f32("cast_film", 1.) > 0.5;
		self.near.clone_from(&live.near);
		let demand = self.demand(profile, film, eye, anchor, items);
		self.near.clear();
		let mut left = profile.forms.budget;
		let maximum = profile.forms.maximum;
		let mut used = live.places.used();
		for (&alias, before) in &live.shapes {
			let count = live.places.count(alias);
			if let Some(next) = self.shapes.get(&alias) {
				used = used.saturating_sub(count * before.points).saturating_add(count * next.points);
			}
		}
		let mut copies = HashMap::<u32, usize>::new();
		for (_, alias, id, far) in demand {
			let n = self.shapes[&alias].points;
			if n > left { continue }
			left -= n;
			let count = copies.entry(alias).or_default();
			if *count >= live.places.count(alias) {
				if far && used + n + maximum / 3 > maximum { continue }
				used += n;
				if used > maximum { return false }
			}
			*count += 1;
			self.near.insert((alias, id));
		}
		true
	}


	/// The alias belongs exclusively to this pack. Reuse an existing model
	/// only when its topology, joints and texture coordinates all match.
	pub fn make(&mut self, alias: u32, base: &mut MobyClass) -> Option<MobyClass> {
		let lib = &super::profile()?.forms;
		self.shapes.remove(&alias);
		if (lib.styles.is_empty() && lib.rigid.is_empty())
			|| base.mesh.faces.is_empty()
			|| base.mesh.lit.is_some()
			|| !base.mesh.colours.is_empty()
			|| !base.flat.is_empty()
			|| base.mesh.uvs.len() != base.mesh.positions.len()
		{
			return None;
		}
		let id = detail_key::key(base);
		if !lib.styles.contains_key(&id) && let Some(&finish) = lib.rigid.get(&id) {
			let path = lib.dir.join("rigid").join(format!("{id:016x}.mesh"));
			detail::rigid(base, &path, id, finish)?;
			return None;
		}
		let &kind = lib.styles.get(&id)?;
		let offset = 1152. + ((kind - 32) * 96) as f32;
		let path = lib.form_path(id, base)?;
		if crate::devtune::f32("face_probe", 0.) > 0.5 {
			eprintln!("face_probe: candidate alias={alias:#x} key={id:016x} mesh={}", path.display());
		}
        let (high, kept) = detail::shape(base, &path, id, offset)?;
        let own = kept < 0.5;
		let points = high.mesh.positions.len();
		let shell = path.with_extension("hull");
		let hull = crate::refused::check(&shell, Hull::read(&shell, points, base.mesh.faces.len()), "does not fit its model: the PS2 model stays");
		if hull.is_none() && !crate::slim::is_file(&shell) {
			crate::refused::note(&path, "its .hull file is missing: the PS2 model stays");
		}
		let hull = hull?;
		let radius = base.bsphere[3].abs() / base.scale.abs().max(0.0001);
		self.shapes.insert(alias, Template { id, points, radius, hull, own, wait: false, bare: false });
		for uv in &mut base.mesh.uvs {
			uv[0] += offset;
		}
		eprintln!(
			"studio: form {id:016x} style {kind} {} -> {} faces, layout kept {kept:.2}{}",
			base.mesh.faces.len(),
			high.mesh.faces.len(),
			if own { ", page of its own" } else { "" }
		);
		Some(high)
	}
	/// Stable priority with hysteresis across the LOD boundary. The persistent
	/// limit caps pooled vertices including inactive slots, not just this draw.
	/// `film`: the game's own film camera; only what stands before it counts, not the hero's place, and a long lens brings things nearer.
	pub fn aim(&mut self, level: usize, film: bool, eye: Option<[f32; 3]>, anchor: [f32; 3], items: impl Iterator<Item = Instance>) -> bool {
		if self.shapes.is_empty() {
			return false;
		}
		let Some(profile) = super::profile() else { return false };
		self.places.next(|alias| self.shapes.get(&alias).map(|f| f.points));
		if !profile.presets.get(&level).is_some_and(|p| p.family != 2 && !p.match_keys.is_empty()) {
			self.near.clear();
			return false;
		}
		let film = eye.is_some() && film && crate::devtune::f32("cast_film", 1.) > 0.5;
		let demand = self.demand(profile, film, eye, anchor, items);
		self.settle(&profile.forms, demand);
		self.old.end();
		!self.near.is_empty()
	}
	/// Who wants the detailed body, the most important first: (weight, body, record, only for its size).
	fn demand(&mut self, profile: &super::Profile, film: bool, eye: Option<[f32; 3]>, anchor: [f32; 3], items: impl Iterator<Item = Instance>) -> Vec<(f32, u32, u32, bool)> {
		let mut demand = Vec::new();
		// RAC_TUNE view_cull: a figure out of the picture (in the list for its shadow and reflection) needs no detailed form.
		let own_view = crate::view_cull::on();
		// view_cull_body: a figure keeps its detailed form until it is this many pixels large in our picture. 0 = off: at save 0047 8 such
		// bodies became 60 (221 -> 899 thousand vertices), more than the pool of the new draw holds (crowd.rs EXTRA_I): they were built and sent
		// anew in every picture, more than twice the time.
		let by_size = own_view.then(|| crate::devtune::f32("view_cull_body", 0.)).filter(|&px| px > 0.);
		let zoom = crate::view_cull::zoom();
		for item in items {
			let Some(form) = self.shapes.get(&item.alias) else { continue };
			let distance = |v: [f32; 3]| (0..3).map(|k| (item.position[k] - v[k]).powi(2)).sum::<f32>().sqrt();
			let d = if film { eye.map_or(1e6, distance) / zoom } else { distance(anchor).min(eye.map_or(1e6, distance)) };
			let apparent = (form.radius * item.scale.abs()).clamp(0.29, 5.25);
			let bias = if self.near.contains(&(item.alias, item.id)) {
				1.24
			} else {
				1.
			};
			let score = apparent.sqrt() * bias / (0.61 + d);
			// [P83 OWN-PAGE] A body with a page of its own also has colours of its own: its PS2 mesh would jump to other ones as it comes nearer.
			// So it stays detailed much farther out, last in line for the budget.
			let least = if form.own { 0.02 } else if profile.quality >= 3 { 0.044 } else { 0.079 };
			let pixels = 2. * form.radius * item.scale.abs() * crate::viewer::fardraw::FOCAL * zoom * bias / eye.map_or(d, distance).max(0.1);
			if own_view && d >= 6. && crate::view_cull::aside(item.position, form.radius * item.scale.abs()) { continue }
			let far = score <= least;
			if form.wait || form.bare {
				if !far {
					self.old.note(item.alias, item.id, form.id, if form.wait { "its pictures are not ready" } else { "no picture of its own for the game's texture" });
				}
				continue;
			}
			if !far || by_size.is_some_and(|px| pixels > px) {
				// [P83] What stands right before the camera comes first, by distance alone: a big body farther away never takes its place.
				demand.push((if d < 6. { 1000. - d } else { score }, item.alias, item.id, far))
			}
		}
		demand.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then_with(|| (a.1, a.2).cmp(&(b.1, b.2))));
		demand
	}
	/// Vertices of this picture, then places on the card, in the order of `demand`.
	fn settle(&mut self, lib: &Library, demand: Vec<(f32, u32, u32, bool)>) {
		let mut budget = lib.budget;
		self.near.clear();
		let (wanted, mut left_out) = (demand.len(), 0usize); // [P83]
		let mut chosen = Vec::new();
		let mut keep = HashMap::<u32, usize>::new();
		for (_, alias, id, far) in demand {
			let form = &self.shapes[&alias];
			if form.points > budget {
				left_out += form.points;
				self.old.note(alias, id, form.id, "too many vertices in this picture");
				continue;
			}
			budget -= form.points;
			*keep.entry(alias).or_default() += 1;
			chosen.push((alias, id, far));
		}
		let mut used = HashMap::<u32, usize>::new();
		for (alias, id, far) in chosen {
			let n = self.shapes[&alias].points;
			let count = used.get(&alias).copied().unwrap_or(0);
			if count >= self.places.count(alias) {
				// What is only there for its size never takes the last third: near figures need it.
				let fits = !far || self.places.used() + n + lib.maximum / 3 <= lib.maximum;
				// First the places nobody needs now, then those of whoever comes later in the order.
				if !fits || !(self.places.take(alias, n, lib.maximum, &keep) || self.places.take(alias, n, lib.maximum, &used)) {
					left_out += n;
					self.old.note(alias, id, self.shapes[&alias].id, "no place on the card");
					continue;
				}
			}
			self.places.touch(alias, count);
			used.insert(alias, count + 1);
			self.near.insert((alias, id));
		}
		// [P83] One line per change (the first 60): how full the budget is and what found no place.
		let now = (self.near.len(), wanted, lib.budget - budget, left_out);
		if now != self.told.0 && self.told.1 < 60 {
			self.told = (now, self.told.1 + 1);
			eprintln!("studio: {} of {} bodies near the camera detailed, {} vertices of {}, {} found no place, {} of {} kept on the card", now.0, now.1, now.2, lib.budget, now.3, self.places.used(), lib.maximum);
		}
	}
	/// Places that went back in the last `aim`: (body, how many of its last slots). The pack gives those slots to others.
	pub fn returned(&mut self) -> Vec<(u32, usize)> {
		self.places.returned()
	}
	/// Corners that this body hands to the rays (`trace`).
	pub fn corners(&self, alias: u32) -> Option<usize> {
		self.shapes.get(&alias).map(|f| f.hull.samples.len())
	}
	pub fn applies(&self, alias: u32, id: u32) -> bool {
		self.near.contains(&(alias, id))
	}
	pub fn reserve_points(&self, level: usize) -> usize {
        let Some(profile) = super::profile() else { return 0 };
        if !profile.presets.get(&level).is_some_and(|p| p.family != 2 && !p.match_keys.is_empty()) || profile.forms.styles.is_empty() {
            return 0;
        }
        profile.forms.maximum.saturating_sub(self.places.used())
    }

    /// [P83 PAGE-WAIT] A detailed body whose page has a layout of its own would wear the game's page in the wrong places until its pages are
    /// decoded. Held back = it is not chosen, the PS2 mesh is drawn.
    pub fn hold(&mut self, alias: u32, wait: bool) {
        if let Some(t) = self.shapes.get_mut(&alias) {
            t.wait = wait;
        }
    }

    /// [P89 PAINT] Not chosen while `bare`.
    pub fn bare(&mut self, alias: u32, bare: bool) {
        if let Some(t) = self.shapes.get_mut(&alias).filter(|t| t.bare != bare) {
            t.bare = bare;
            eprintln!("studio: body {alias:#x}: {}", if bare { "no page of its own for the game's texture, the PS2 body stands in" } else { "its own page is there" });
        }
    }

    /// [P83 OWN-PAGE] The PS2 mesh of this body must not be drawn with the detailed mesh's page.
    pub fn own_page(&self, alias: u32) -> bool {
        self.shapes.get(&alias).is_some_and(|t| t.own)
    }

	/// The loaded form's source geometry, including forms temporarily held for their pages.
	pub fn form_key(&self, alias: u32) -> Option<u64> {
		self.shapes.get(&alias).map(|t| t.id)
	}

	pub fn pending(&self, alias: u32) -> bool {
		self.shapes.get(&alias).is_some_and(|t| t.wait || t.bare)
	}

    pub fn has(&self, alias: u32) -> bool {
		self.shapes.contains_key(&alias)
	}
	/// The low-cost RT silhouette follows the deformed corners of the actual
	/// high-density skin, even when either LOD is independently re-ordered.
	pub fn trace(
		&self,
		scene: &mut super::trace::Trace,
		alias: u32,
		points: &[[f32; 3]],
		origin: [f32; 3],
		rows: [[f32; 3]; 3],
		scale: f32,
	) -> bool {
		let Some(form) = self.shapes.get(&alias) else { return false };
		if points.len() != form.points {
			return false;
		}
		scene.sampled_hull(points, &form.hull, origin, rows, scale);
		true
	}
}
impl super::super::Gpu {
	pub fn studio_viewpoint(&self) -> Option<[f32; 3]> {
		self.metalenv.studio.view
	}
}

/// When a replacement exists, do not draw an older version of the same
/// unit from an immutable winner skin stream.
pub fn approved(id:u64)->bool {
    super::profile().is_some_and(|p|p.forms.approved.contains(&id))
}
