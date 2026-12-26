//! [PC] The disc's own shape of a map in the player's cache folder (beside the walls and the shaders): the first flight of a session knows it too.
//! Whatever is wrong with the file, or another data pack since: the scene layers compare it at the arrival (travel.rs `came`), it is only a guess.
use super::{Box3, Grid, Own, Part, Picture, Room, V3, cells::Cells};
use std::path::PathBuf;
use std::sync::Arc;

/// Changes with the form of the file.
const HEAD: u32 = 0x4f57_4e01;
const MOST: u64 = 64 << 20;

fn file(level: usize, chunk: usize) -> PathBuf {
	std::env::var_os("RAC_GSGPU_CACHEDIR").map(PathBuf::from).unwrap_or_else(crate::pcopts::player_dir).join("own_shape").join(format!("{level}_{chunk}.bin"))
}

struct Out(Vec<u32>);
impl Out {
	fn list<T: bytemuck::Pod>(&mut self, v: &[T]) {
		self.0.push(v.len() as u32);
		self.0.extend(bytemuck::cast_slice::<T, u8>(v).chunks_exact(4).map(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]])));
	}
}
struct In<'a>(&'a [u32]);
impl In<'_> {
	fn one(&mut self) -> Option<u32> {
		let (a, rest) = self.0.split_first()?;
		self.0 = rest;
		Some(*a)
	}
	fn list<T: bytemuck::Pod>(&mut self) -> Option<Vec<T>> {
		let n = self.one()? as usize;
		let (a, rest) = self.0.split_at_checked(n.checked_mul(size_of::<T>() / 4)?)?;
		self.0 = rest;
		Some(bytemuck::pod_collect_to_vec(a))
	}
}

fn words(o: &Own, sum: u32) -> Vec<u32> {
	let mut w = Out(vec![HEAD, sum, o.parts.len() as u32]);
	for p in &o.parts {
		w.0.push(p.piece as u32);
		w.list(&p.at);
		w.list(&p.uv);
		w.list(&p.ink);
		w.list(&p.faces.iter().map(|f| [f.0, f.1[0], f.1[1], f.1[2]]).collect::<Vec<_>>());
		w.list(&p.free.iter().map(|&f| u32::from(f)).collect::<Vec<_>>());
		w.list(&p.closed);
	}
	w.0.push(o.pictures.len() as u32);
	for (k, p) in &o.pictures {
		w.0.extend([*k, p.w as u32, p.h as u32]);
		w.list(&p.rgba);
	}
	w.0.push(o.out.len() as u32);
	for (name, i) in &o.out {
		w.0.push(*i as u32);
		w.list(&name.chars().map(u32::from).collect::<Vec<_>>());
	}
	w.list(&o.room.stay.boxes);
	w.list(&o.room.soup);
	w.list(&o.room.hit);
	w.0.push(u32::from(o.room.cut.is_some()));
	if let Some(c) = &o.room.cut {
		let (side, out, stay) = c.sets();
		w.0.push(side.to_bits());
		w.list(&out);
		w.list(&stay);
	}
	let end = crc32fast::hash(bytemuck::cast_slice(&w.0));
	w.0.push(end);
	w.0
}
fn shape(level: usize, chunk: usize, all: &[u32]) -> Option<(u32, Own)> {
	let (end, all) = all.split_last()?;
	if crc32fast::hash(bytemuck::cast_slice(all)) != *end { return None; }
	let mut r = In(all);
	if r.one()? != HEAD { return None; }
	let sum = r.one()?;
	let parts = (0..r.one()?).map(|_| Some(Part {
		piece: r.one()? as usize, at: r.list()?, uv: r.list()?, ink: r.list()?,
		faces: r.list::<[u32; 4]>()?.into_iter().map(|f| (f[0], [f[1], f[2], f[3]])).collect(),
		free: r.list::<u32>()?.into_iter().map(|f| f != 0).collect(), closed: r.list()?,
	})).collect::<Option<Vec<_>>>()?;
	let pictures = (0..r.one()?).map(|_| {
		let (k, w, h) = (r.one()?, r.one()? as usize, r.one()? as usize);
		Some((k, Picture { w, h, rgba: r.list()? })).filter(|p| p.1.rgba.len() == w * h)
	}).collect::<Option<_>>()?;
	let out = (0..r.one()?).map(|_| { let i = r.one()? as usize; Some((r.list::<u32>()?.into_iter().filter_map(char::from_u32).collect(), i)) }).collect::<Option<_>>()?;
	let area: &'static [Box3] = super::area(level)?;
	let (stay, soup, hit) = (Grid::new(r.list::<Box3>()?), r.list::<[V3; 3]>()?, r.list::<[u32; 4]>()?);
	let cut = if r.one()? == 0 { None } else { Some(Cells::from_sets(f32::from_bits(r.one()?), r.list()?, r.list()?)) };
	if !r.0.is_empty() || soup.len() != hit.len() { return None; }
	let room = Arc::new(Room { level, area, stay, cut, soup, hit });
	Some((sum, Own { level, chunk, parts, pictures, out, area, tint: Default::default(), room }))
}

/// On a thread of its own: another map may come meanwhile.
pub(super) fn put(sum: u32, o: Arc<Own>) {
	let _ = std::thread::Builder::new().name("own-shape".into()).spawn(move || {
		let path = file(o.level, o.chunk);
		let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
		let bytes = words(&o, sum);
		let done = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&tmp, bytemuck::cast_slice::<u32, u8>(&bytes))).and_then(|()| std::fs::rename(&tmp, &path));
		if let Err(e) = done {
			let _ = std::fs::remove_file(&tmp);
			eprintln!("original shape: {} cannot be written: {e}", path.display());
		}
	});
}
pub(super) fn get(level: usize, chunk: usize) -> Option<(u32, Arc<Own>)> {
	let path = file(level, chunk);
	if std::fs::metadata(&path).ok()?.len() > MOST { return None; }
	let b = std::fs::read(&path).ok().filter(|b| b.len() % 4 == 0)?;
	let r = shape(level, chunk, &bytemuck::pod_collect_to_vec::<u8, u32>(&b));
	if r.is_none() { eprintln!("original shape: {} is damaged or of another version, made again at the arrival", path.display()); }
	r.map(|(n, o)| (n, Arc::new(o)))
}
