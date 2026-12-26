//! Additional admission proofs for immutable source meshes. No map or slot keys.
use crate::viewer::studio::snapshot::Live;

// Only the existing single-display adapters call this. A file-local index
// changes between banks, even for the same source. Never infer a picture
// from the first material of the body or a second, ambiguous tail.
pub(super) fn local_tail(a: &Live<'_>) -> Option<u32> {
    let c = a.class;
    let mut key = None;
    for &(mat, face) in &c.mesh.faces {
        if face.iter().all(|&i| (i as usize) < c.colour_start) {
            continue;
        }
        if face
            .iter()
            .any(|&i| (i as usize) < c.colour_start || i as usize >= c.mesh.positions.len())
            || mat & rac_formats::mobies::KEY_MASK != mat
            || mat >> 16 != 1
            || key.is_some_and(|k| k != mat)
        {
            return None;
        }
        key = Some(mat);
    }
    key.filter(|k| a.textures.contains_key(k))
}

// A rigid billboard can have a large ratio to a very small class unit.
// Prove a bounded transform and bounded world vertices instead of clamping.
pub(super) fn rigid_scale(a: &Live<'_>) -> bool {
    let c = a.class;
    if crate::devtune::f32("s09_rigid", 0.) <= 0.5
        || a.pose.is_some()
        || a.stretched
        || a.additive
        || a.alpha != 128
        || a.costume_crc != 0
        || a.part != 0
        || c.joints != 0
        || c.mesh.faces.len() != 2
        || !(64.0..=1024.0).contains(&a.scale)
    {
        return false;
    }
    if !a.axes.iter().all(|axis| {
        let len = axis.iter().map(|x| x * x).sum::<f32>();
        len.is_finite() && (0.99..=1.01).contains(&len)
    }) {
        return false;
    }
    let max_origin = a.origin.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
    c.mesh.positions.iter().all(|p| {
        let radius = p.iter().map(|x| x.abs()).sum::<f32>() * a.scale;
        max_origin + radius < 99990.0
    })
}
