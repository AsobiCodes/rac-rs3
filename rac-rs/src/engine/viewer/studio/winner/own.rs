//! The disc's own pieces as rows of the packet, where they stand instead of our bodies (`viewer/own_shape.rs`): closed and cut out faces in the
//! same renderer as everything else, with smooth normals of their own. Pictures the packet has are used, the others come in as new pages.
use super::backend::{Data, piece};
use crate::viewer::own_shape::{self as shape, Kind, Own, Part, corners, cross, dot, page_key, sub};
use std::collections::{HashMap, HashSet};
type V3 = [f32; 3];
/// Faces that meet at less than this angle look round (cosine of 40 degrees).
const ROUND: f32 = 0.766;
/// The point normal counts alone (visibility.wgsl `encode`).
const SMOOTH: i8 = -80;

fn word(b: &[u8], at: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(4 * at..4 * at + 4)?.try_into().ok()?)) }
fn rows(g: &Data) -> Vec<[f32; 24]> { bytemuck::pod_collect_to_vec(&g["instances"][..g["instances"].len() / 96 * 96]) }

/// The pages a row's nearest form uses.
fn pages_of(g: &Data, row: &[f32; 24]) -> HashSet<usize> {
	let k = 4 * row[15] as usize;
	let b = &g["batches"];
	let (Some(start), Some(n), Some(m)) = (word(b, k), word(b, k + 1), word(b, k + 2)) else { return HashSet::new() };
	(start as usize..(start + n + m) as usize).step_by(3)
		.filter_map(|i| Some(f32::from_bits(word(&g["vertices"], 8 * word(&g["indices"], i)? as usize + 3)?) as usize)).collect()
}

/// What goes out of the packet: our bodies, whatever stands in for them too. `old`: the rows the disc's pieces had.
struct Leave { old: HashMap<usize, usize>, hide: HashSet<usize>, pairs: Option<Vec<u8>> }
/// Only read here: a packet the new pieces do not fit into keeps ours.
fn leave(own: &Own, g: &Data) -> Option<Leave> {
	let table = std::str::from_utf8(g.get("instances.tsv")?).ok()?;
	let back: HashSet<usize> = own.parts.iter().map(|p| p.piece).collect();
	let all = rows(g);
	let (mut hide, mut old, mut loose) = (HashSet::new(), HashMap::new(), Vec::new());
	for (id, line) in table.lines().skip(1).enumerate() {
		let mut c = line.split_whitespace().skip(1);
		let (asset, _mesh, placement, piece) = (c.next()?, c.next()?, c.next()?, c.next()?);
		if asset == "PAL" {
			if let Some(p) = piece.parse().ok().filter(|p| back.contains(p)) { old.insert(p, id); }
		} else if asset == "fixture" || asset == "-" { loose.push(id); }
		else if placement.parse().is_ok_and(|p| own.out.contains(&(asset.to_owned(), p))) { hide.insert(id); }
	}
	let ours = hide.len();
	let vast: Vec<_> = own.parts.iter().map(Part::bounds).filter(shape::vast).collect();
	hide.extend(old.values().copied());
	let pairs: Vec<[u32; 2]> = g.get("source_replacements").map(|b| bytemuck::pod_collect_to_vec(&b[..b.len() / 8 * 8])).unwrap_or_default();
	let known: HashSet<usize> = pairs.iter().map(|p| p[1] as usize).collect();
	let (gone, left): (Vec<[u32; 2]>, Vec<[u32; 2]>) = pairs.into_iter().partition(|p| hide.contains(&(p[0] as usize)));
	// One body may stand for several: it goes only with all of them.
	let held: HashSet<u32> = left.iter().map(|p| p[1]).collect();
	let both: HashSet<u32> = gone.iter().map(|p| p[1]).filter(|p| held.contains(p)).collect();
	if !both.is_empty() { eprintln!("original shape: packet: {} bodies stay, they stand for a piece that is not in the list too: {:?}", both.len(), left.iter().filter(|p| both.contains(&p[1])).take(20).collect::<Vec<_>>()); }
	hide.extend(gone.iter().filter(|p| !held.contains(&p[1])).map(|p| p[1] as usize));
	// Added bodies that stand for nothing of the disc belong to our shape.
	hide.extend(loose.into_iter().filter(|id| !known.contains(id) && all.get(*id).is_some_and(|r| (own.on([r[12], r[13], r[14]]) || vast.iter().any(|b| shape::within(b, [r[12], r[13], r[14]]))) && r[16].max(r[17]).max(r[18]) > 0.6)));
	eprintln!("original shape: packet: {ours} placements of ours, {} rows hidden, {} rows of the disc made anew", hide.len(), old.len());
	Some(Leave { old, hide, pairs: g.contains_key("source_replacements").then(|| bytemuck::cast_slice(&left).to_vec()) })
}
impl Leave {
	fn go(self, g: &mut Data) -> Option<()> {
		let rows = g.get_mut("instances")?;
		for id in self.hide { if let Some(w) = rows.get_mut(96 * id + 92..96 * id + 96) { w.copy_from_slice(&(-1f32).to_le_bytes()); } }
		if let Some(p) = self.pairs { g.insert("source_replacements".into(), p); }
		Some(())
	}
}

/// Every corner's normal: the faces that meet in this place and look nearly the same way.
fn normals(parts: &[Part]) -> Vec<Vec<[V3; 3]>> {
	use rayon::prelude::*;
	let at = |p: V3| p.map(|v| (v * 200.).round() as i32);
	let flat: Vec<Vec<V3>> = parts.par_iter().map(|p| p.faces.iter().map(|f| corners(p, f.1).map_or([0.; 3], |t| cross(sub(t[1], t[0]), sub(t[2], t[0])))).collect()).collect();
	let mut meet: Vec<([i32; 3], u32, u32)> = parts.iter().enumerate().flat_map(|(i, p)| p.faces.iter().enumerate()
		.flat_map(move |(j, f)| f.1.into_iter().filter_map(move |v| Some((at(*p.at.get(v as usize)?), i as u32, j as u32))))).collect();
	meet.par_sort_unstable();
	parts.par_iter().enumerate().map(|(i, p)| p.faces.iter().enumerate().map(|(j, f)| {
		let n = flat[i][j];
		let l = dot(n, n).sqrt().max(1e-12);
		f.1.map(|v| {
			let Some(k) = p.at.get(v as usize).map(|&x| at(x)) else { return [0., 0., 1.] };
			let mut sum = [0f32; 3];
			for &(_, a, b) in meet[meet.partition_point(|m| m.0 < k)..].iter().take_while(|m| m.0 == k) {
				let o = flat[a as usize][b as usize];
				let c = dot(o, n) / (dot(o, o).sqrt().max(1e-12) * l);
				// The disc winds neighbours either way.
				if c.abs() >= ROUND { for q in 0..3 { sum[q] += o[q] * c.signum(); } }
			}
			let s = dot(sum, sum).sqrt();
			if s > 1e-12 { sum.map(|x| x / s) } else { [0., 0., 1.] }
		})
	}).collect()).collect()
}

struct Pages { known: HashMap<u32, usize>, vast: HashMap<u32, usize>, made: Vec<u32>, first: usize }
impl Pages {
	fn of(&mut self, key: u32, vast: bool) -> usize {
		if let Some(&p) = if vast { &self.vast } else { &self.known }.get(&key) { return p; }
		let p = self.first + self.made.len();
		self.made.push(key);
		if vast { &mut self.vast } else { &mut self.known }.insert(key, p);
		p
	}
}
/// One piece: its corners, then the closed and the cut out faces.
/// `taken`: per picture of the piece whether every face of it is here (then the older renderer owes nothing of it).
/// `vast`: a piece as large as a ship keeps its pictures for itself (`own_pages`), with no gain of the map's rooms on them.
fn mesh(p: &Part, normal: &[[V3; 3]], own: &Own, kinds: &HashMap<u32, Kind>, old: Option<&HashSet<usize>>, pages: &mut Pages, taken: &mut HashMap<u32, bool>, out: &mut Data) -> [u32; 2] {
	let vast = shape::vast(&p.bounds());
	let mut lists: [Vec<u32>; 2] = Default::default();
	let mut seen: HashMap<(u32, usize, [i8; 4]), u32> = HashMap::new();
	for (i, &(key, f)) in p.faces.iter().enumerate() {
		let page = page_key(key);
		let kind = match kinds.get(&page) { None => Kind::Veil, Some(_) if p.closed.contains(&page) => Kind::Closed, Some(&k) => k };
		// Water, effects and glass keep the road they have.
		let here = kind != Kind::Veil && (p.free.get(i) != Some(&true) || vast || old.is_some_and(|o| pages.known.get(&page).is_some_and(|k| o.contains(k)))) && corners(p, f).is_some();
		*taken.entry(page).or_insert(true) &= here;
		if !here { continue; }
		let slot = pages.of(page, vast);
		let wrap = key >> crate::shrubs::WRAP_SHIFT & 3;
		let size = own.pictures.get(&page).map_or([64., 64.], |t| [t.w as f32, t.h as f32]);
		for (c, &v) in f.iter().enumerate() {
			let n = normal[i][c];
			let n8 = [(n[0] * 127.).round() as i8, (n[1] * 127.).round() as i8, (n[2] * 127.).round() as i8, SMOOTH];
			let count = out["vertices"].len() / 32;
			let id = *seen.entry((v, slot * 4 + wrap as usize, n8)).or_insert_with(|| {
				let mut uv = p.uv.get(v as usize).copied().unwrap_or([0.; 2]);
				for k in 0..2 { if wrap >> k & 1 == 1 { uv[k] = uv[k].clamp(0.5 / size[k], 1. - 0.5 / size[k]); } }
				let ink = p.ink.get(v as usize).copied().unwrap_or([128.; 4]);
				let at = p.at[v as usize];
				let b = out.get_mut("vertices").unwrap();
				b.extend_from_slice(bytemuck::cast_slice(&[at[0], at[1], at[2], slot as f32 - pages.first as f32, uv[0], uv[1]]));
				b.extend([0, 1, 2].map(|k| ink[k].clamp(0., 255.) as u8));
				b.push(255);
				b.extend(n8.map(|v| v as u8));
				count as u32
			});
			lists[usize::from(kind == Kind::Cut)].push(id);
		}
	}
	let ix = out.get_mut("indices").unwrap();
	for l in &lists { ix.extend_from_slice(bytemuck::cast_slice(l)); }
	[lists[0].len() as u32, lists[1].len() as u32]
}

/// Material class and gain the packet gives the disc's pictures (the middle one).
fn material(g: &Data) -> [f32; 6] {
	let table = std::str::from_utf8(g.get("catalog.tsv").map_or(&[][..], |v| v)).unwrap_or("");
	let mut all: Vec<[f32; 8]> = table.lines().enumerate().filter(|(_, l)| l.split_whitespace().next().and_then(|k| u32::from_str_radix(k, 16).ok()).is_some_and(|k| k < 0x4_0000))
		.filter_map(|(i, _)| g["pages"].get(32 * i..32 * i + 32).map(bytemuck::pod_read_unaligned)).collect();
	if all.is_empty() { return [2., 0., 1., 1., 1., 0.]; }
	let mut kinds: HashMap<u32, usize> = HashMap::new();
	for p in &all { *kinds.entry(p[2] as u32).or_default() += 1; }
	let kind = kinds.iter().max_by_key(|k| (k.1, std::cmp::Reverse(*k.0))).map_or(2, |k| *k.0);
	let mut mid = |k: usize| { all.sort_by(|a, b| a[k].total_cmp(&b[k])); all[all.len() / 2][k] };
	let gain = [mid(4), mid(5), mid(6)];
	eprintln!("original shape: {} pictures of the disc in the packet, classes {kinds:?}, middle gain {gain:?}", all.len());
	[kind as f32, 0., gain[0], gain[1], gain[2], 0.]
}

pub(super) fn apply(d: &wgpu::Device, dir: &std::path::Path, level: usize, terrain: usize, wait: bool, g: &mut Data) -> Option<()> {
	let Some(own) = shape::get(level, terrain, wait, super::super::early::ahead(), super::super::early::still) else { return Some(()) };
	let t = std::time::Instant::now();
	let lines_in = g.get("instances.tsv")?.split(|&c| c == b'\n').filter(|l| !l.is_empty()).count();
	if lines_in != g["instances"].len() / 96 + 1 {
		eprintln!("original shape: map {level}: the table of rows is not whole ({lines_in}), the packet stays as it is");
		return Some(());
	}
	if g["instances.tsv"].last() != Some(&b'\n') { g.get_mut("instances.tsv")?.push(b'\n'); }
	let leave = leave(&own, g)?;
	let all = rows(g);
	let kinds: HashMap<u32, Kind> = own.pictures.iter().map(|(&k, p)| (k, p.kind())).collect();
	let table = std::str::from_utf8(g.get("catalog.tsv")?).ok()?;
	let known = table.lines().enumerate().filter_map(|(i, l)| Some((u32::from_str_radix(l.split_whitespace().next()?, 16).ok()?, i))).collect();
	let mut pages = Pages { known, vast: HashMap::new(), made: Vec::new(), first: g["pages"].len() / 32 };
	let mut out: Data = ["vertices", "indices", "pages", "batches", "instances", "bank0", "bank1", "bank2", "remove"].map(|k| (k.to_owned(), Vec::new())).into_iter().collect();
	let normal = normals(&own.parts);
	let (first, mut lines, mut n) = (all.len(), String::new(), 0u32);
	let mut faces = [0u32; 2];
	let mut ties: Vec<[u32; 3]> = Vec::new();
	for (p, normal) in own.parts.iter().zip(&normal) {
		let start = (out["indices"].len() / 4) as u32;
		let had = leave.old.get(&p.piece).map(|&id| pages_of(g, &all[id]));
		let mut taken = HashMap::new();
		let [solid, cut] = mesh(p, normal, &own, &kinds, had.as_ref(), &mut pages, &mut taken, &mut out);
		if solid + cut == 0 { continue; }
		ties.extend(taken.into_iter().map(|(page, all)| [p.piece as u32, page, u32::from(all)]));
		let b = p.bounds();
		let (c, h): (V3, V3) = (std::array::from_fn(|k| 0.5 * (b[0][k] + b[1][k])), std::array::from_fn(|k| 0.5 * (b[1][k] - b[0][k]) + 0.01));
		let row = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., c[0], c[1], c[2], n as f32, h[0], h[1], h[2], 300., 300., 300., 1., 0f32];
		out.get_mut("instances")?.extend_from_slice(bytemuck::cast_slice(&row));
		out.get_mut("batches")?.extend_from_slice(bytemuck::cast_slice(&[start, solid, cut, n]));
		lines.push_str(&format!("{}\tPAL\t-\t-\t{}\n", first + n as usize, p.piece));
		n += 1;
		faces[0] += solid / 3;
		faces[1] += cut / 3;
	}
	if n == 0 {
		eprintln!("original shape: map {level}: no piece of the disc could be made, the new bodies stay");
		return Some(());
	}
	let [kind, mask, r, gr, b, row] = material(g);
	let mut layers = [0u32; 3];
	let better = super::disc_pages::pictures(dir, level, &own, &pages.made);
	for (i, key) in pages.made.iter().enumerate() {
		let pic = better.get(key).unwrap_or(&own.pictures[key]);
		let side = pic.w.min(pic.h);
		let bank = if side >= 1024 { 2 } else if side > 128 { 1 } else { 0 };
		let [r, gr, b] = if pages.vast.get(key) == Some(&(pages.first + i)) { [1.; 3] } else { [r, gr, b] };
		out.get_mut("pages")?.extend_from_slice(bytemuck::cast_slice(&[bank as f32, layers[bank] as f32, kind, mask, r, gr, b, super::disc_pages::row(row)]));
		out.get_mut(&format!("bank{bank}"))?.extend(super::page_pics::chain(bytemuck::cast_slice(&pic.rgba), pic.w, pic.h, super::page_pics::SIDE[bank]));
		layers[bank] += 1;
	}
	let made = pages.made.len() as u32;
	out.insert("counts".into(), bytemuck::cast_slice(&[n, n, n, layers[0], layers[1], layers[2], 0, made]).to_vec());
	let have = |i: usize| word(&g["counts"], i).unwrap_or(0);
	let most = d.limits().max_texture_array_layers;
	let size = |k: &str| (g[k].len() + out[k].len()) as u64;
	if have(7) + made + g.get("skin_count").and_then(|b| word(b, 6)).unwrap_or(0) > 2048 || (0..3).any(|i| have(3 + i) + layers[i] > most)
		|| size("vertices").max(size("indices")) > d.limits().max_buffer_size || !super::packet::fits(d, (have(1) + n).into(), (have(2) + n).into())
		|| size("instances") > d.limits().max_storage_buffer_binding_size as u64 {
		// Only these bodies stay as they were; the map keeps its new scenery.
		eprintln!("original shape: map {level}: the disc's pieces do not fit this card, the new bodies stay");
		return Some(());
	}
	leave.go(g)?;
	piece::append_piece(g, out);
	g.get_mut("instances.tsv")?.extend(lines.into_bytes());
	let keys: Vec<u32> = pages.made.iter().enumerate().flat_map(|(i, &k)| [k, (pages.first + i) as u32]).collect();
	super::page_pics::own(d, dir, g, &keys);
	super::skin_scan::OWN.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&keys);
	// A big piece (a whole tube) has pages of its own.
	for (&key, &page) in pages.known.iter().chain(&pages.vast) {
		let f = shape::tone(level, key);
		if f == [1.; 3] { continue; }
		let Some(row) = g.get_mut("pages")?.get_mut(32 * page + 16..32 * page + 28) else { continue };
		for (b, f) in row.chunks_exact_mut(4).zip(f) { let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]) * f; b.copy_from_slice(&v.to_le_bytes()); }
	}
	g.insert("own_ties".into(), bytemuck::cast_slice(&ties).to_vec());
	g.insert("own_pages".into(), bytemuck::cast_slice(&keys).to_vec());
	super::tint::apply(d, &own, g);
	super::packet::spans(g)?;
	eprintln!("original shape: map {level}: {n} pieces, {} closed and {} cut out faces, {made} new pictures {layers:?}, {:.2} s", faces[0], faces[1], t.elapsed().as_secs_f32());
	Some(())
}
