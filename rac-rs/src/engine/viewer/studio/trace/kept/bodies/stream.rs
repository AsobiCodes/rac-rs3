//! Refresh one aligned pose without truncating later rows of this allocation.
//! A triangle token certifies absolute indices only. A row version still
//! certifies the complete pose plus triangles, as in the original path.
use super::{Arc, Bodies, Body, Point, Triangle, pack, sound};
use super::super::{Known, world};

impl Bodies {
    pub(crate) fn streaming(&self) -> bool { self.stream && self.enabled() }

    pub(crate) fn set_streaming(&mut self, stream: bool, pack: bool) {
        self.stream = stream;
        self.pack = pack;
    }

    // A changed ordering can require fresh storage even for a familiar
    // mesh. With contiguous inputs, keep the same checks as refresh().
    pub(crate) fn place(&self, body: &Body<'_>, pos: &mut Vec<Point>) -> bool {
        if !self.streaming() || body.points.samples.is_some() {
            return body.points.place(pos, &body.rows, &body.origin, body.local);
        }
        let src = body.points.all;
        if body.local {
            let valid = if self.pack { pack::local(src, body) } else { sound(src, &body.rows, &body.origin) };
            if !valid { return false; }
            pos.extend_from_slice(src);
        } else {
            let at = pos.len();
            pos.resize(at + src.len(), [0.; 3]);
            let place = if self.pack { pack::transform } else { transform };
            if !place(&mut pos[at..], src, body) {
                pos.truncate(at);
                return false;
            }
        }
        true
    }

    // Shells have borrowed topology, so every new triangle must be
    // validated. An outlier discards the tentative run and takes the
    // original filtering path, which can still admit the valid faces.
    pub(crate) fn shell_faces(
        &self, body: &Body<'_>, base: u32, tri: &mut Vec<Triangle>,
    ) -> bool {
        if !self.streaming() || body.faces.len() < 256 { return false; }
        if self.pack { return pack::append(body, base, tri); }
        let count = body.points.len() as u32;
        let start = tri.len();
        let mut bad = [false; 3];
        tri.extend(body.faces.iter().map(|&(_, f)| {
            for i in 0..3 { bad[i] |= f[i] >= count; }
            f.map(|i| i.wrapping_add(base))
        }));
        if bad.into_iter().any(|b| b) {
            tri.truncate(start);
            return false;
        }
        true
    }

    // Some(false) means the current row was overwritten but failed validation.
    // The caller must take the ordinary append path which truncates it first.
    pub(super) fn refresh(
        &mut self, start: (usize, usize), body: &Body<'_>, pos: &mut [Point], tri: &[Triangle],
        (last, _, indices): (&Bodies, &[Point], &[Triangle]),
    ) -> Option<bool> {
        if body.points.samples.is_some() && !self.pack && !self.prep { return None; }
        let row = self.rows.get_mut(self.used)?;
        let src = body.points.all;
        if (row.points.start, row.faces.start) != start || row.points.len() != body.points.len()
            || row.faces.len() != body.faces.len() || row.source.is_none() != body.local
        {
            return None;
        }
        let dst = pos.get_mut(row.points.clone())?;
        let faces = tri.get(row.faces.clone())?;
        // A Weak pins the allocation. Borrowed shells have no such owner:
        // compare every triangle, even if the input pointer is unchanged.
        let same = match row.owner.topology(&body.owner) {
            Some(same) => same,
            _ if self.prep && !matches!(&body.owner, super::Owner::Borrowed) => false,
            _ if self.pack => pack::same_faces(faces, body.faces, start.0 as u32),
            _ => equal_faces(faces, body.faces, start.0 as u32),
        };
        if !same { return None; }

        let matrix = body.matrix();
        if self.pack || body.points.samples.is_some() {
            if !pack::refresh(row, dst, body, matrix) { return Some(false); }
        } else if body.local {
            if !body.points.same(dst) {
                if !sound(src, &body.rows, &body.origin) { return Some(false); }
                dst.copy_from_slice(src);
                row.version = crate::viewer::pose_cache::new_token();
            } else if matrix != row.matrix && !sound(src, &body.rows, &body.origin) {
                return Some(false);
            }
        } else {
            let source = row.source.as_mut()?;
            if matrix != row.matrix || !body.points.same(source) {
                if !transform(dst, src, body) { return Some(false); }
                if let Some(unique) = Arc::get_mut(source) {
                    unique.copy_from_slice(src);
                } else {
                    *source = Arc::from(src);
                }
                row.version = crate::viewer::pose_cache::new_token();
            }
        }
        // Independently populated alternating allocations can converge on
        // the same topology. Share its token only after exact comparison.
        if self.used < last.used && let Some(old) = last.rows.get(self.used)
            && old.topology != 0 && row.topology != old.topology
            && row.faces == old.faces
            && ((self.prep && row.points.start == old.points.start
                && old.owner.topology(&body.owner) == Some(true))
                || indices.get(old.faces.clone()) == Some(faces))
        {
            row.topology = old.topology;
        }
        row.matrix = matrix;
        row.owner = body.owner.clone();
        self.end = Some((row.points.end, row.faces.end));
        self.used += 1;
        Some(true)
    }

    pub(super) fn streamed_prefix(&self, old: &Self, mut known: Option<Known>) -> Option<Known> {
        let mut end = known.as_ref().map_or((0, 0), |k| (k.points, k.faces));
        for (a, b) in self.rows[..self.used].iter().zip(&old.rows[..old.used]) {
            if a.topology == 0 || a.topology != b.topology || a.points != b.points ||
                a.faces != b.faces || (a.points.start, a.faces.start) != end { break; }
            let k = known.get_or_insert_with(|| Known { points: 0, faces: 0, dirty: Vec::new() });
            if a.version == 0 || a.version != b.version {
                match k.dirty.last_mut() {
                    Some(d) if d.end == a.points.start => d.end = a.points.end,
                    _ => k.dirty.push(a.points.clone()),
                }
            }
            end = (a.points.end, a.faces.end);
            (k.points, k.faces) = end;
        }
        known
    }
}

// Ignore the texture word. A subtraction from a validated absolute triangle
// cannot underflow. Comparing local indices avoids wrapping invalid inputs.
fn equal_faces(out: &[Triangle], input: &[(u32, Triangle)], base: u32) -> bool {
    let (a, tail) = out.as_chunks::<4>();
    let (b, rest) = input.as_chunks::<4>();
    for (a, b) in a.iter().zip(b) {
        let mut different = 0;
        for i in 0..4 {
            for j in 0..3 {
                different |= (a[i][j] - base) ^ b[i].1[j];
            }
        }
        if different != 0 { return false; }
    }
    tail.iter().zip(rest).all(|(a, b)| a.map(|i| i - base) == b.1)
}

// Same world() arithmetic. Check all coordinates without a branch on each
// vertex. Unordered comparisons reject NaNs as well as overflows.
pub(super) fn transform(dst: &mut [Point], src: &[Point], body: &Body<'_>) -> bool {
    let (out, tail) = dst.as_chunks_mut::<4>();
    let (input, rest) = src.as_chunks::<4>();
    let mut invalid = [false; 12];
    for (group, points) in out.iter_mut().zip(input) {
        let placed = points.map(|p| world(&p, &body.rows, &body.origin));
        *group = placed;
        for i in 0..12 {
            invalid[i] |= !(placed[i / 3][i % 3].abs() <= 1e5);
        }
    }
    for (q, p) in tail.iter_mut().zip(rest) {
        *q = world(p, &body.rows, &body.origin);
    }
    !invalid.into_iter().any(|bad| bad) && tail.as_flattened().iter().all(|x| x.abs() <= 1e5)
}
