//! Bodies of ours that stand for small things of the disc whose colour is the instance's alone (`Looks::original_tint`, bolts on the sewer tubes
//! of R&C3's Aquatos): the packet knows only the picture. Placements of one colour get a copy of their body with pages of their own, the same
//! picture layers under another gain. The old rows stay hidden, so every number that was handed out before stays good.
use super::backend::{Data, piece};
use crate::viewer::own_shape::Own;
use std::collections::{BTreeMap, HashMap, HashSet};
type V3 = [f32; 3];

/// Colours are held in steps, so that a map with hundreds of them needs few copies.
const STEP: f32 = 0.2;
/// The factor on the picture's linear colour for an instance colour (128 = plain). The hue is the disc's, softened, because our own light adds
/// its colour again; of the brightness only the root is taken.
fn factor(ink: V3) -> [u32; 4] {
	let most = ink.iter().copied().fold(1f32, f32::max);
	let step = |v: f32| (v / STEP).round() as u32;
	[step(ink[0] / most), step(ink[1] / most), step(ink[2] / most), step((most / 81.).sqrt().clamp(0.6, 1.8))]
}
fn gain(f: [u32; 4]) -> V3 { std::array::from_fn(|k| 0.75 * STEP * f[3] as f32 * (STEP * f[k] as f32).max(0.1).powf(1.5)) }

fn read<T: bytemuck::Pod>(g: &Data, key: &str) -> Vec<T> {
	let n = std::mem::size_of::<T>();
	g.get(key).map_or_else(Vec::new, |b| bytemuck::pod_collect_to_vec(&b[..b.len() / n * n]))
}

/// After the disc's own pieces are in. None = nothing changed.
pub(super) fn apply(d: &wgpu::Device, own: &Own, g: &mut Data) -> Option<()> {
	if own.tint.is_empty() { return None; }
	let table = std::str::from_utf8(g.get("instances.tsv")?).ok()?;
	let rows: Vec<[f32; 24]> = read(g, "instances");
	// Neither a piece that is replaced nor the body that stands in for it: a hidden stand-in would bring the disc's piece back.
	let swapped: HashSet<u32> = read::<[u32; 2]>(g, "source_replacements").into_iter().flatten().collect();
	// Body (first batch, forms) and colour: the rows that wear them, with their labels.
	let mut by: BTreeMap<(usize, usize, [u32; 4]), Vec<(usize, String)>> = BTreeMap::new();
	for (id, line) in table.lines().skip(1).enumerate() {
		let Some((_, label)) = line.split_once(char::is_whitespace) else { continue };
		let mut c = label.split_whitespace();
		let (Some(asset), Some(piece)) = (c.next(), c.nth(2)) else { continue };
		let Some(&ink) = piece.parse().ok().and_then(|p: usize| own.tint.get(&p)) else { continue };
		let Some(r) = rows.get(id).filter(|r| asset != "PAL" && r[23] >= 0. && r[22] >= 1. && !swapped.contains(&(id as u32))) else { continue };
		by.entry((r[15] as usize, r[22] as usize, factor(ink))).or_default().push((id, label.to_owned()));
	}
	if by.is_empty() { return None; }
	let (v, ix): (Vec<[u32; 8]>, Vec<u32>) = (read(g, "vertices"), read(g, "indices"));
	let (batches, pages): (Vec<[u32; 4]>, Vec<[f32; 8]>) = (read(g, "batches"), read(g, "pages"));
	let counts: Vec<u32> = read(g, "counts");
	let mut out: Data = ["vertices", "indices", "pages", "batches", "instances", "bank0", "bank1", "bank2", "remove"].map(|k| (k.to_owned(), Vec::new())).into_iter().collect();
	let mut made: HashMap<(usize, [u32; 4]), usize> = HashMap::new();
	let (mut twins, mut hide, mut lines) = (Vec::<u32>::new(), Vec::new(), String::new());
	let (mut at, mut links, mut body, mut corners) = (0u32, 0u32, 0usize, 0u32);
	for ((first, forms, f), wearers) in &by {
		let k = gain(*f);
		for b in batches.get(*first..first + forms)? {
			let list = ix.get(b[0] as usize..(b[0] + b[1] + b[2]) as usize)?;
			let mut seen: HashMap<u32, u32> = HashMap::new();
			let start = at;
			for &i in list {
				let id = if let Some(&id) = seen.get(&i) { id } else {
					let mut p = *v.get(i as usize)?;
					let page = f32::from_bits(p[3]) as usize;
					let new = if let Some(&n) = made.get(&(page, *f)) { n } else {
						let mut row = *pages.get(page)?;
						for c in 0..3 { row[4 + c] *= k[c]; }
						// `append_piece` counts the layer from the end of its bank.
						row[1] -= *counts.get(3 + row[0] as usize)? as f32;
						out.get_mut("pages")?.extend_from_slice(bytemuck::cast_slice(&row));
						let n = made.len();
						twins.extend([(pages.len() + n) as u32, page as u32]);
						made.insert((page, *f), n);
						n
					};
					p[3] = (new as f32).to_bits();
					out.get_mut("vertices")?.extend_from_slice(bytemuck::cast_slice(&p));
					corners += 1;
					seen.insert(i, corners - 1);
					corners - 1
				};
				out.get_mut("indices")?.extend_from_slice(&id.to_le_bytes());
			}
			at += list.len() as u32;
			out.get_mut("batches")?.extend_from_slice(bytemuck::cast_slice(&[start, b[1], b[2], links]));
			links += wearers.len() as u32;
		}
		for (id, label) in wearers {
			let mut r = rows[*id];
			r[15] = body as f32;
			out.get_mut("instances")?.extend_from_slice(bytemuck::cast_slice(&r));
			lines.push_str(&format!("{}\t{label}\n", rows.len() + hide.len()));
			hide.push(*id);
		}
		body += forms;
	}
	let have = |i: usize| counts.get(i).copied().unwrap_or(u32::MAX / 2);
	let skins = read::<u32>(g, "skin_count").get(6).copied().unwrap_or(0);
	let size = |k: &str| (g[k].len() + out[k].len()) as u64;
	if pages.len() + made.len() + skins as usize > 2048 || size("vertices").max(size("indices")) > d.limits().max_buffer_size
		|| !super::packet::fits(d, u64::from(have(1)) + body as u64, u64::from(have(2)) + u64::from(links))
		|| size("instances") > d.limits().max_storage_buffer_binding_size as u64 {
		eprintln!("original shape: the colours of {} small bodies do not fit, they stay plain", hide.len());
		return None;
	}
	eprintln!("original shape: {} small bodies in {} colours of the disc, {} forms and {} pages more, {} faces", hide.len(), by.keys().map(|k| k.2).collect::<HashSet<_>>().len(), body, made.len(), at / 3);
	out.insert("counts".into(), bytemuck::cast_slice(&[hide.len() as u32, body as u32, links, 0, 0, 0, 0, made.len() as u32]).to_vec());
	let old = g.get_mut("instances")?;
	for id in hide { old[96 * id + 92..96 * id + 96].copy_from_slice(&(-1f32).to_le_bytes()); }
	piece::append_piece(g, out);
	g.get_mut("instances.tsv")?.extend(lines.into_bytes());
	// A page with a relief of its own hands it on; the pictures themselves lie there once.
	let relief: Vec<[u32; 4]> = read(g, "relief_rows");
	let more: Vec<[u32; 4]> = twins.chunks_exact(2).flat_map(|t| relief.iter().filter(|r| r[0] == t[1]).map(|r| [t[0], r[1], r[2], r[3]])).collect();
	if !more.is_empty() { g.get_mut("relief_rows")?.extend_from_slice(bytemuck::cast_slice(&more)); }
	g.insert("tint_pages".into(), bytemuck::cast_slice(&twins).to_vec());
	Some(())
}
/// The new pages keep the material bits of the old ones. After the loader has cleared those of all added pages.
pub(super) fn style(g: &mut Data) {
	let twins: Vec<[u32; 2]> = read(g, "tint_pages");
	let Some(s) = g.get_mut("style") else { return };
	for [new, old] in twins {
		let (n, o) = (192 + 4 * new as usize, 192 + 4 * old as usize);
		if n.max(o) + 4 <= s.len() { s.copy_within(o..o + 4, n); }
	}
}
