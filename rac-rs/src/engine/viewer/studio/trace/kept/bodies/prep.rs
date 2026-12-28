//! A changed ordering need not discard the remainder of an alternating buffer.
//! Only write at the two live cursors. An older row may be read in place again
//! only when BOTH cursors reach its exact starts (stream::refresh), so neither
//! of its ranges has been overwritten. The other buffer stays read-only.
use super::{Arc, Bodies, Body, Point, Row, Triangle, pack};
use crate::viewer::pose_cache::new_token;

impl Bodies {
    // All samples have passed admission. The owner pins the ordered faces,
    // never the pose. On failure Trace::append truncates both tentative tails
    // and falls back to the original validation and per-face filtering.
    pub(super) fn prepare(
        &mut self, start: (usize, usize), body: &Body<'_>,
        pos: &mut Vec<Point>, tri: &mut Vec<Triangle>,
        (previous, _, indices): (&Bodies, &[Point], &[Triangle]),
    ) -> bool {
        let points = start.0..start.0 + body.points.len();
        let faces = start.1..start.1 + body.faces.len();
        let version = new_token();
        let mut topology = version;

        // A completed, uncompacted row proves every local index fits.
        // Look around the current ordinal for insertions and departures.
        let prior = previous.find_mesh(self.used, body);
        if let Some(old) = prior {
            let Some(src) = indices.get(old.faces.clone()) else { return false };
            if old.points.start == start.0 {
                topology = old.topology;
                if tri.len() == start.1 {
                    tri.extend_from_slice(src);
                } else {
                    output(tri, start.1, src.len()).copy_from_slice(src);
                }
            } else {
                let dst = output(tri, start.1, src.len());
                // Both bases are within POS_LIMIT. Modular addition of their
                // difference is exactly (index - old_base) + current_base.
                let delta = (start.0 as u32).wrapping_sub(old.points.start as u32);
                for (out, &index) in dst.as_flattened_mut().iter_mut().zip(src.as_flattened()) {
                    *out = index.wrapping_add(delta);
                }
            }
        } else if !fresh_faces(output(tri, start.1, faces.len()), body, start.0 as u32) {
            return false;
        }

        let source = if body.local {
            if body.points.samples.is_none() && pos.len() == start.0 {
                pos.extend_from_slice(body.points.all);
            } else {
                pack::gather(output(pos, start.0, points.len()), body);
            }
            if !pack::local(&pos[points.clone()], body) { return false; }
            None
        } else {
            // The last overflow group uses world vertices. Gather sampled
            // corners once into the exact source snapshot, then transform.
            let spare = self.rows.get_mut(self.used).and_then(|row| row.source.take());
            let mut src = spare.filter(|s| s.len() == points.len());
            if let Some(unique) = src.as_mut().and_then(Arc::get_mut) {
                pack::gather(unique, body);
            } else {
                src = Some(body.points.snapshot());
            }
            let dst = output(pos, start.0, points.len());
            if !pack::transform(dst, src.as_deref().unwrap(), body) { return false; }
            src
        };

        self.end = Some((points.end, faces.end));
        let next = Row {
            version, topology, points, faces, matrix: body.matrix(), source,
            owner: body.owner.clone(),
        };
        if let Some(row) = self.rows.get_mut(self.used) {
            *row = next;
            self.used += 1;
        } else {
            self.push(next);
        }
        true
    }

    // A changed row stops the prefix comparison. Later meshes can still
    // have byte-identical indices. Match the two sorted lists by address,
    // requiring the same absolute indices, independent of the current pose.
    #[cfg(feature = "scene-winner")]
    pub(in crate::viewer::studio::trace) fn clean_faces(&self, last: &Self) -> Vec<super::Range<usize>> {
        let mut clean: Vec<super::Range<usize>> = Vec::new();
        if !self.prep || !self.streaming() || !last.enabled() { return clean; }
        let mut old = last.rows[..last.used].iter().peekable();
        for row in &self.rows[..self.used] {
            while old.peek().is_some_and(|p| p.faces.start < row.faces.start) {
                old.next();
            }
            let Some(p) = old.peek() else { break };
            if p.faces != row.faces || p.points.start != row.points.start { continue; }
            if !(p.topology != 0 && p.topology == row.topology)
                && p.owner.topology(&row.owner) != Some(true) { continue; }
            let bytes = row.faces.start * 12..row.faces.end * 12;
            match clean.last_mut() {
                Some(run) if run.end == bytes.start => run.end = bytes.end,
                _ => clean.push(bytes),
            }
        }
        clean
    }

    fn find_mesh(&self, at: usize, body: &Body<'_>) -> Option<&Row> {
        let first = at.saturating_sub(4).min(self.used);
        let last = (at + 5).min(self.used);
        let matches = |row: &&Row| {
            row.faces.len() == body.faces.len() && row.points.len() <= body.points.len()
                && row.owner.topology(&body.owner) == Some(true)
        };
        self.rows[..self.used].get(at).filter(matches)
            .or_else(|| self.rows[first..last].iter().find(matches))
    }
}

fn output<T: Default + Clone>(buffer: &mut Vec<T>, start: usize, len: usize) -> &mut [T] {
    if buffer.len() < start + len { buffer.resize(start + len, T::default()); }
    &mut buffer[start..start + len]
}

fn fresh_faces(dst: &mut [Triangle], body: &Body<'_>, base: u32) -> bool {
    let count = body.points.len() as u32;
    let mut bad = [false; 3];
    for (out, &(_, face)) in dst.iter_mut().zip(body.faces) {
        for j in 0..3 {
            bad[j] |= face[j] >= count;
            out[j] = face[j].wrapping_add(base);
        }
    }
    !bad.into_iter().any(|b| b)
}
