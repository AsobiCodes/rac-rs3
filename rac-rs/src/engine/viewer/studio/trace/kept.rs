//! The moved scenery (moved.rs) stands in front of the bodies in the moving geometry of every picture: up to 190 000 triangles that nearly always
//! stay where they are. A piece is written again only when its place changed since THIS buffer was filled (two buffers take turns, reuse.rs), and
//! the comparison with the last picture and the boxes of the casters leave out what is known. What stands in the buffers and in the groups is
//! byte for byte what writing everything anew gives (tests at the end). RAC_TUNE moved_keep=0: everything anew in every picture, as before.
use super::{IDENTITY, POS_LIMIT, TRI_LIMIT};
use std::ops::Range;
mod update;
#[cfg(feature="scene-winner")]
pub(super) mod box_scan;
pub(super) mod bodies;
pub(super) mod admission;

// Keep the same first 31 local transforms. Additional build groups
// split only the world-space overflow. Vertex math is unchanged.
pub(super) const MAX: usize = 64;
pub(super) const FORMER: usize = 32;
pub(super) fn capacity() -> usize {
    if !crate::serve::on() && crate::devtune::f32("ray_blocks",0.)>=0.5 { MAX } else { FORMER }
}
const GROUP: usize = 16384;

/// One group of the moving geometry (chunks.rs).
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Span { pub points: Range<usize>, pub faces: Range<usize>, pub matrix: [f32; 12] }

/// The place of a mesh as an instance of its own. The final slot is reserved for overflow, using world-space vertices.
/// Singular and near-singular matrices must never become TLAS transforms.
pub(super) fn placement(spans: usize, local: bool, rows: [[f32; 3]; 3], origin: [f32; 3]) -> Option<[f32; 12]> {
	if !local || spans >= FORMER - 1 { return None; }
	let [a, b, c] = rows;
	let det = a[0] * (b[1] * c[2] - b[2] * c[1]) - b[0] * (a[1] * c[2] - a[2] * c[1]) + c[0] * (a[1] * b[2] - a[2] * b[1]);
	if !det.is_finite() || det.abs() < 1e-8 { return None; }
	Some(std::array::from_fn(|i| if i % 4 == 3 { origin[i / 4] } else { rows[i % 4][i / 4] }))
}
/// A mesh is complete: its group, or a part of the last one.
pub(super) fn end(spans: &mut Vec<Span>, local: bool, vertices: usize, triangles: usize, matrix: [f32; 12]) {
	let mut start = (0, 0);
	let full = spans.len() >= FORMER && spans.len() >= capacity();
    let pack_overflow = local && spans.len()>=FORMER && crate::devtune::f32("ray_blocks",0.)>=1.5;
	if let Some(last) = spans.last_mut() {
		start = (last.points.end, last.faces.end);
		if triangles == start.1 { return; }
		if full || ((!local || pack_overflow) && last.faces.len() < GROUP && triangles - last.faces.start <= GROUP * 2) {
			last.points.end = vertices;
			last.faces.end = triangles;
			return;
		}
	}
	if triangles > start.1 { spans.push(Span { points: start.0..vertices, faces: start.1..triangles, matrix }); }
}
pub(super) fn allowed(origin: [f32; 3], scale: f32) -> bool {
	scale.is_finite() && (0.0001..=64.).contains(&scale) && origin.iter().all(|v| v.is_finite() && v.abs() < 1e4)
}
pub(super) fn turned(axes: [[f32; 3]; 3], scale: f32) -> [[f32; 3]; 3] {
	axes.map(|a| {
		let f = scale / (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(0.001);
		a.map(|x| x * f)
	})
}
fn world(p: &[f32; 3], rows: &[[f32; 3]; 3], origin: &[f32; 3]) -> [f32; 3] {
	std::array::from_fn(|r| origin[r] + p[0] * rows[0][r] + p[1] * rows[1][r] + p[2] * rows[2][r])
}
/// If each component is <= 450, |origin| + 3*64*450 < 100000. Test unusual inputs with the original transform, including NaNs.
fn sound(points: &[[f32; 3]], rows: &[[f32; 3]; 3], origin: &[f32; 3]) -> bool {
	bounded_local(points.as_flattened()) || !points.iter().any(|p| world(p, rows, origin).iter().any(|x| !x.is_finite() || x.abs() > 1e5))
}
/// The corners at the end of `pos`: as they are for an instance of its own (`own`), else in the world. False = refused, nothing written.
pub(super) fn place<'a>(pos: &mut Vec<[f32; 3]>, points: impl Iterator<Item = &'a [f32; 3]>, rows: &[[f32; 3]; 3], origin: &[f32; 3], own: bool) -> bool {
	let start = pos.len();
	if own {
		pos.extend(points.copied());
		if !sound(&pos[start..], rows, origin) { pos.truncate(start); return false; }
	} else {
		for p in points {
			let q = world(p, rows, origin);
			if q.iter().any(|a| !a.is_finite() || a.abs() > 1e5) { pos.truncate(start); return false; }
			pos.push(q);
		}
	}
	true
}
// A contiguous check over local XYZ bits. Exponent/significand order on
// nonnegative floats puts infinities and all NaNs beyond the limit too.
#[inline]
fn bounded_local(values: &[f32]) -> bool {
	const LIMIT: u32 = 450f32.to_bits();
	let mut groups = values.chunks_exact(16);
	let mut invalid = [false; 16];
	for group in &mut groups {
		for i in 0..16 { invalid[i] |= (group[i].to_bits() & 0x7fff_ffff) > LIMIT; }
	}
	!invalid.into_iter().any(|b| b) && groups.remainder().iter().all(|v| v.to_bits() & 0x7fff_ffff <= LIMIT)
}

/// The triangles of one tie, round their middle.
pub(super) struct Piece { pub tie: usize, pub points: Vec<[f32; 3]>, pub faces: Vec<(u32, [u32; 3])>, pub centre: [f32; 3] }

#[derive(Clone, Copy, PartialEq, Debug)]
enum State { In, Full, Refused }
/// What one buffer holds of a piece, and for which place it was written.
#[derive(Clone, Debug)]
pub(super) struct Slot {
	era: u32, tie: usize, at: [u64; 12],
	points: Range<usize>, faces: Range<usize>,
	own: Option<[f32; 12]>, before: usize, state: State,
	low: [f32; 3], high: [f32; 3],
}
/// The moving geometry of a picture while it is collected. `groups`: None = one mesh for all, else the groups and whether they have places of their own.
pub(super) struct Out<'a> { pub pos: &'a mut Vec<[f32; 3]>, pub tri: &'a mut Vec<[u32; 3]>, pub groups: Option<(&'a mut Vec<Span>, bool)> }

/// The other buffer after the swap. Its slots describe its own point ranges.
pub(super) struct Snapshot<'a> { pub pos: &'a [[f32; 3]], pub slots: &'a [Slot] }

fn pose(a: &[f64; 12], piece: &Piece) -> ([[f32; 3]; 3], [f32; 3], f32) {
	let axes: [[f32; 3]; 3] = std::array::from_fn(|k| std::array::from_fn(|r| a[3 * k + r] as f32));
	let origin = std::array::from_fn(|r| ((0..3).map(|k| a[3 * k + r] * piece.centre[k] as f64).sum::<f64>() + a[9 + r]) as f32);
	let scale = axes[0].iter().map(|v| v * v).sum::<f32>().sqrt();
	(axes, origin, scale)
}
const NOTHING: ([f32; 3], [f32; 3]) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
fn wider(b: &mut ([f32; 3], [f32; 3]), points: &[[f32; 3]]) {
	// Four corners side by side: the same smallest and largest values, a NaN is passed over as `min` / `max` do.
	let (mut lo, mut hi): ([f32; 12], [f32; 12]) = (std::array::from_fn(|i| b.0[i % 3]), std::array::from_fn(|i| b.1[i % 3]));
	let mut groups = points.as_flattened().chunks_exact(12);
	for g in &mut groups {
		for i in 0..12 {
			lo[i] = if g[i] < lo[i] { g[i] } else { lo[i] };
			hi[i] = if g[i] > hi[i] { g[i] } else { hi[i] };
		}
	}
	finish_wider(b, lo, hi, groups.remainder());
}
fn finish_wider(b: &mut ([f32; 3], [f32; 3]), mut lo: [f32; 12], mut hi: [f32; 12], tail: &[f32]) {
	for (i, &v) in tail.iter().enumerate() { lo[i] = lo[i].min(v); hi[i] = hi[i].max(v); }
	for i in 0..12 { b.0[i % 3] = b.0[i % 3].min(lo[i]); b.1[i % 3] = b.1[i % 3].max(hi[i]); }
}

/// The moved pieces at the front of the emptied buffer. `slots` = what this buffer still holds from the picture it was filled for. Gives the number
/// of pieces that were written. `era` counts the sets of pieces.
pub(super) fn follow(o: &mut Out<'_>, pieces: &[Piece], guests: impl Iterator<Item = (usize, Option<[f64; 12]>)>, era: u32, slots: &mut Vec<Slot>, keep: bool, previous: Option<Snapshot<'_>>) -> usize {
	let n = follow_tail(o, pieces, guests, era, slots, keep, previous);
	let (points, faces) = prefix(slots);
	o.pos.truncate(points);
	o.tri.truncate(faces);
	n
}

pub(super) fn prefix(slots: &[Slot]) -> (usize, usize) {
	slots.last().map_or((0, 0), |s| (s.points.end, s.faces.end))
}

/// Leave the old body suffix intact only if the scenery still fits its ranges.
pub(super) fn follow_tail(o: &mut Out<'_>, pieces: &[Piece], guests: impl Iterator<Item = (usize, Option<[f64; 12]>)>, era: u32, slots: &mut Vec<Slot>, keep: bool, previous: Option<Snapshot<'_>>) -> usize {
	let want: Vec<(usize, [f64; 12])> = guests.filter_map(|(tie, at)| {
		let i = pieces.binary_search_by_key(&tie, |p| p.tie).ok()?;
		(!pieces[i].faces.is_empty()).then_some((i, at?))
	}).collect();
	if keep && slots.len() == want.len() && slots.iter().zip(&want).all(|(s, w)| s.era == era && s.tie == pieces[w.0].tie)
		&& let Some(n) = again(o, pieces, &want, slots, previous) { return n; }
	o.pos.clear();
	o.tri.clear();
	slots.clear();
	if let Some((spans, _)) = &mut o.groups { spans.clear(); }
	for (i, at) in &want { let s = anew(o, &pieces[*i], at, era); slots.push(s); }
	want.len()
}
/// As `Trace::add` for a mesh without a class.
fn anew(o: &mut Out<'_>, piece: &Piece, at: &[f64; 12], era: u32) -> Slot {
	let (n, first) = (o.pos.len(), o.tri.len());
	let before = o.groups.as_ref().map_or(0, |g| g.0.len());
	let mut s = Slot { era, tie: piece.tie, at: at.map(f64::to_bits), points: n..n, faces: first..first, own: None, before, state: State::Refused, low: NOTHING.0, high: NOTHING.1 };
	if n + piece.points.len() > POS_LIMIT || first + piece.faces.len() > TRI_LIMIT || piece.points.len() < 3 { s.state = State::Full; return s; }
	let (axes, origin, scale) = pose(at, piece);
	if !allowed(origin, scale) { return s; }
	let rows = turned(axes, scale);
	s.own = o.groups.as_ref().and_then(|g| placement(before, g.1, rows, origin));
	if !place(o.pos, piece.points.iter(), &rows, &origin, s.own.is_some()) { return s; }
	o.tri.extend(piece.faces.iter().map(|&(_, f)| f.map(|i| n as u32 + i)));
	s.points.end = o.pos.len();
	s.faces.end = o.tri.len();
	s.state = State::In;
	let mut b = NOTHING;
	wider(&mut b, &o.pos[s.points.clone()]);
	(s.low, s.high) = b;
	if let Some((spans, local)) = &mut o.groups { end(spans, *local, o.pos.len(), o.tri.len(), s.own.unwrap_or(IDENTITY)); }
	s
}
/// The same pieces in the same order: only what has another place. None = something came in or fell out: all anew.
fn again(o: &mut Out<'_>, pieces: &[Piece], want: &[(usize, [f64; 12])], slots: &mut [Slot], previous: Option<Snapshot<'_>>) -> Option<usize> {
	let (points, faces) = prefix(slots);
	if o.pos.len() < points || o.tri.len() < faces { return None; }
	let (mut n, mut fresh) = (0, Vec::new());
	for (index, (s, (i, at))) in slots.iter_mut().zip(want).enumerate() {
		let bits = at.map(f64::to_bits);
		if s.at == bits { continue; }
		if s.state == State::Full { s.at = bits; continue; } // no room for it, wherever it is
		let (axes, origin, scale) = pose(at, &pieces[*i]);
		if s.state != State::In || !allowed(origin, scale) { return None; }
		let rows = turned(axes, scale);
		let own = o.groups.as_ref().and_then(|g| placement(s.before, g.1, rows, origin));
		if own.is_some() != s.own.is_some() { return None; }
		if let Some(last) = &previous {
			// A failed update falls through to a full rebuild before any points are used.
			let dst = &mut o.pos[s.points.clone()];
			update::piece(s, dst, &pieces[*i], &rows, &origin, last.slots.get(index).map(|old| (old, last.pos)), bits)?;
		} else if own.is_some() {
			if !sound(&pieces[*i].points, &rows, &origin) { return None; }
		} else {
			fresh.clear();
			if !place(&mut fresh, pieces[*i].points.iter(), &rows, &origin, false) { return None; }
			o.pos[s.points.clone()].copy_from_slice(&fresh);
			let mut b = NOTHING;
			wider(&mut b, &fresh);
			(s.low, s.high) = b;
		}
		(s.own, s.at) = (own, bits);
		n += 1;
	}
	if let Some((spans, local)) = &mut o.groups {
		spans.clear();
		for s in slots.iter().filter(|s| s.state == State::In) { end(spans, *local, s.points.end, s.faces.end, s.own.unwrap_or(IDENTITY)); }
	}
	Some(n)
}

/// Where the front of this buffer can differ from the front of the one of the last picture.
pub(super) struct Known { points: usize, faces: usize, dirty: Vec<Range<usize>> }
/// None = other pieces, everything has to be compared.
pub(super) fn known(old: &[Slot], new: &[Slot]) -> Option<Known> {
	let last = new.last()?;
	let alike = |(a, b): (&Slot, &Slot)| a.era == b.era && a.tie == b.tie && a.points == b.points && a.faces == b.faces && a.own.is_some() == b.own.is_some();
	if old.len() != new.len() || !old.iter().zip(new).all(alike) { return None; }
	let mut dirty: Vec<Range<usize>> = Vec::new();
	for (_, s) in old.iter().zip(new).filter(|(a, b)| b.own.is_none() && a.at != b.at && !b.points.is_empty()) {
		match dirty.last_mut() {
			Some(d) if d.end == s.points.start => d.end = s.points.end,
			_ => dirty.push(s.points.clone()),
		}
	}
	Some(Known { points: last.points.end, faces: last.faces.end, dirty })
}
/// The parts of a group's corners that have to be compared with the last picture.
pub(super) fn open_points(k: Option<&Known>, r: &Range<usize>) -> Vec<Range<usize>> {
	let Some(k) = k else { return vec![r.clone()] };
	k.dirty.iter().map(|d| d.start.max(r.start)..d.end.min(r.end)).chain([k.points.max(r.start)..r.end]).filter(|x| x.start < x.end).collect()
}
pub(super) fn open_faces(k: Option<&Known>, r: &Range<usize>) -> Range<usize> {
	k.map_or(r.clone(), |k| k.faces.clamp(r.start, r.end)..r.end)
}
/// Smallest and largest corner of a group. The pieces were measured when they were written.
pub(super) fn extent(slots: &[Slot], pos: &[[f32; 3]], r: &Range<usize>) -> Option<([f32; 3], [f32; 3])> {
	let points = pos.get(r.clone())?;
	let (mut b, at) = scenery_extent(slots, r);
	wider(&mut b, &points[at - r.start..]);
	Some(b)
}

fn scenery_extent(slots: &[Slot], r: &Range<usize>) -> (([f32; 3], [f32; 3]), usize) {
	let mut b = NOTHING;
	let mut at = r.start;
	for s in slots[slots.partition_point(|s| s.points.start < r.start)..].iter().filter(|s| !s.points.is_empty()) {
		if s.points.start != at || s.points.end > r.end { break; }
		wider(&mut b, &[s.low, s.high]);
		at = s.points.end;
	}
	(b, at)
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
