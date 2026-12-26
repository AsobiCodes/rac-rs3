//! Optional middle and far index sets share the validated near vertex buffer.
//! A stream can leave a mesh unchanged with a zero face count. Original PAL
//! vegetation retained for lower density settings never receives new tiers.
use super::{Cursor, Part, Path, Range};
type Face = (usize, [u32; 3]);

pub(super) fn read(p: &Path) -> Option<Vec<u8>> {
    if crate::slim::size(p).ok()? > 256 << 20 { return None; }
    crate::slim::read(p).ok()
}

pub(super) fn faces(cursor: &mut Option<Cursor<'_>>, nv: usize, nf: usize) -> Option<Vec<Face>> {
    let Some(q) = cursor else { return Some(Vec::new()) };
    if q.u()? != nv || q.u()? != nf { return None; }
    let n = q.u()?;
    if n > nf || n > q.0.len() / 16 { return None; }
    let mut list = Vec::with_capacity(n);
    for _ in 0..n {
        list.push((q.u()?, [q.u()? as u32, q.u()? as u32, q.u()? as u32]));
    }
    Some(list)
}

pub(super) struct Stream<'a> {
    list: &'a mut [Face],
    invalid: bool,
    next: usize,
}

impl<'a> Stream<'a> {
    pub(super) fn new(list: &'a mut [Face]) -> Self {
        list.sort_unstable_by_key(|x| x.0);
        Self { list, next: 0, invalid: false }
    }

    // Remap in the temporary stream, not in the live index buffer. A cut near
    // mesh can have valid indices but lack a vertex for one specific material.
    pub(super) fn material(&mut self, id: usize, cache: &[(usize, u32)]) {
        if self.list.is_empty() || self.invalid { return; }
        let start = self.next;
        while let Some((_, tri)) = self.list.get_mut(self.next).filter(|x| x.0 == id) {
            for i in tri {
                let Some(&(_, index)) = cache.get(*i as usize).filter(|v| v.0 == id) else {
                    self.invalid = true;
                    return;
                };
                *i = index;
            }
            self.next += 1;
        }
        self.invalid = self.next == start;
    }

    pub(super) fn finish(self, mesh: usize, tier: &str, indices: &mut Vec<u32>, spans: &mut Vec<(usize, Range<u32>)>) -> Option<()> {
        if self.invalid || self.next != self.list.len() {
            eprintln!("scene mesh {mesh}: incompatible {tier} material indices, keeping preceding detail");
            return Some(());
        }
        for group in self.list.chunk_by(|a, b| a.0 == b.0) {
            let start = u32::try_from(indices.len()).ok()?;
            for &(_, tri) in group { indices.extend(tri); }
            spans.push((group[0].0, start..u32::try_from(indices.len()).ok()?));
        }
        Some(())
    }
}

// The staging manifest pairs each layer with its own immutable distance data.
// Never combine an override vertex buffer with the ordinary directory's indices.
pub(super) fn candidate(name: &str, relative: &str) -> Option<std::path::PathBuf> {
    let bit = match name { "buildings" => 1, "kit" => 2, "props" => 4, "plants" | "moss" => 8, _ => return None };
    if crate::devtune::f32("scene_streams", 0.) as u32 & bit == 0 { return None; }
    let dir = std::path::PathBuf::from(std::env::var_os("RAC_STUDIO_LOD_ROOT")?);
    if !crate::slim::is_file(dir.join(relative)) { return None; }
    eprintln!("studio stream: {relative}");
    Some(dir)
}

pub(super) fn assign(parts: &mut [Part], name: &str, path: Option<&Path>) {
    let distances = path.and_then(|p| super::bands::read(&p.with_extension("bands"), parts.len()));
    let sectors = if parts.iter().any(|p|!p.sectors.is_empty()) {
        path.and_then(|p| super::bands::read(&p.with_extension("view.bands"),parts.len()))
    } else { None };
    if distances.is_some() { eprintln!("studio calibrated: {name} {} meshes",parts.len()); }
    if distances.is_none() && path.is_some_and(|p| crate::slim::is_file(p.with_extension("bands"))) {
        for p in parts { p.light.clear(); p.far.clear(); }
        eprintln!("studio refused invalid bands for {name}");
        return;
    }
    for (i,p) in parts.iter_mut().enumerate() {
        if p.light.is_empty() && p.far.is_empty() { continue; }
        if let Some(b) = &distances {
            let table=if p.sectors.is_empty() { b } else { sectors.as_ref().unwrap_or(b) };
            p.adaptive = Some(Box::new(table[i].clone()));
            continue;
        }
        p.bands = match name {
            "plants" => Some([14., 36.]),
            "moss" => Some([10., 26.]),
            "props" if !p.far.is_empty() => Some([22., 76.]),
            "kit" | "buildings" if !p.far.is_empty() => Some([34., 125.]),
            _ => None,
        };
    }
}

impl Part {
    // Nearest point of the transformed box, never the centre of a whole cell.
    pub(super) fn band(&self, eye: [f32; 3], (center, extent): ([f32; 3], [f32; 3])) -> u8 {
        let Some([mid, far]) = self.bands else { return 0 };
        let delta: [f32; 3] = std::array::from_fn(|k| ((center[k] - eye[k]).abs() - extent[k]).max(0.));
        let d2 = delta[0]*delta[0] + delta[1]*delta[1] + delta[2]*delta[2];
        #[cfg(feature="scene-winner")]
        let d2 = d2 * super::step_rule::zoom().powi(2);
        if d2 > far * far && !self.far.is_empty() { 2 }
        else if d2 > mid * mid && !self.light.is_empty() { 1 }
        else { 0 }
    }
}
