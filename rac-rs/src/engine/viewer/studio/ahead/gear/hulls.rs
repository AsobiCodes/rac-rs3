//! Immutable, already-validated shadow topology for the small figure
//! manifest. Path selection, pose, and the figure's live counts stay
//! with Casting. Loose files and missing pairs take the ordinary path.
use super::{Stamp, figures, unpack, verified};
use crate::viewer::studio::casting::Hull;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) fn enabled() -> bool { crate::devtune::f32("hull_arrive", 0.) > 0.5 }

pub(super) struct Cached {
    stamp: Stamp,
    points: usize,
    hull: Arc<Hull>,
}

pub(in crate::viewer::studio) fn hull(path: &Path, points: usize, faces: usize) -> Option<Arc<Hull>> {
    if !enabled() || !figures::enabled() { return None; }
    verified(path, "hull_hit", |cache| {
        let entry = cache.hulls.get(path)?;
        if entry.points != points || entry.hull.faces.len() != faces { return None; }
        Some((entry.stamp.clone(), entry.hull.clone()))
    })
}

// The caller already checked DETAIL01 and the manifest ID. The last
// word is the original face count; the detailed triangle count cannot
// validate a shadow hull. The normal mesh reader still validates all
// class-dependent attributes against the live model.
fn counts(mesh: &[u8]) -> Option<(usize, usize)> {
    let word = |at: usize| Some(u32::from_le_bytes(mesh.get(at..at + 4)?.try_into().ok()?) as usize);
    let points = word(16)?;
    let triangles = word(20)?;
    let faces = word(40)?;
    if !(3..=152_000).contains(&points) || !(1..=216_000).contains(&triangles)
        || [word(24)?, word(28)?, word(32)?].iter().any(|&cut| cut > points)
        || mesh.len() != 44 + 48 * points + 16 * triangles || faces == 0
    { return None; }
    Some((points, faces))
}

// One pair per admitted mesh. Charge retained vector capacities against
// the same figure allowance as the mesh, never a second cache budget.
pub(super) fn warm(mesh_path: &Path, mesh: &[u8], left: usize) -> Option<(PathBuf, Cached, usize)> {
    let (points, faces) = counts(mesh)?;
    let path = mesh_path.with_extension("hull");
    let minimum = 16 + 12 * faces as u64 + 4 * 3;
    let maximum = 16 + 12 * faces as u64 + 4 * points as u64;
    if minimum > figures::FILE || minimum > left as u64 { return None; }
    match std::fs::metadata(&path) {
        Ok(meta) => {
            // Tidy leaves tiny hulls loose. Warm only the file-system
            // cache. Even an in-place edit with identical timestamps must
            // reach the ordinary live reader, including its repair path.
            if meta.is_file() && meta.len() < 4096 && (minimum..=maximum).contains(&meta.len()) {
                let mut scratch = [0; 4096];
                std::fs::File::open(&path).ok()?.read_exact(&mut scratch[..meta.len() as usize]).ok()?;
            }
            return None;
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(_) => return None,
    }
    let (stamp, mut file) = Stamp::open_packed(&path)?;
    let size = stamp.size();
    if !(minimum..=maximum.min(figures::FILE)).contains(&size) || stamp.packed > 2 * figures::FILE
        || size + stamp.packed > left as u64
    { return None; }
    // The stamp read already opened the selected pack and consumed its
    // header. Finish that handle, then revalidate the path on publication.
    let mut packed = vec![0; stamp.packed as usize];
    packed[..24].copy_from_slice(&stamp.header);
    file.read_exact(&mut packed[24..]).ok()?;
    drop(file);
    let bytes = unpack(&packed, &stamp)?;
    drop(packed);
    let hull = Hull::parse(&bytes, points, faces)?;
    let cost = size_of::<Hull>() + size_of::<Cached>()
        + hull.samples.capacity() * size_of::<usize>()
        + hull.faces.capacity() * size_of::<(u32, [u32; 3])>();
    if cost > left || Stamp::read(&path).as_ref() != Some(&stamp) { return None; }
    Some((path, Cached { stamp, points, hull: Arc::new(hull) }, cost))
}
