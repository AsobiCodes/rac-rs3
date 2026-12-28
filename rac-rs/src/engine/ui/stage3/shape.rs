//! The menu turntable uses only the referenced corners for centring,
//! radius and scale. Each extreme over finite positions is unchanged if
//! we visit each point once in first-use order. Preserve all vertices,
//! including loose points used by the pose updates in reshape.
use crate::mesh::Mesh;
use std::collections::BTreeMap;

pub(super) struct Shape {
    pub groups: BTreeMap<u32, Vec<u32>>,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub fallback: Vec<[f32; 3]>,
    pub used: Vec<u32>,
}

pub(super) fn prepare(mesh: &Mesh) -> Option<Shape> {
    let _span = crate::viewer::profile::span("ui_points");
    let n = mesh.positions.len();
    let mut groups = BTreeMap::<u32, Vec<u32>>::new();
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    let mut used = Vec::with_capacity(n.min(mesh.faces.len().saturating_mul(3)));
    let mut seen = vec![false; n];
    let missing = mesh.normals.len() < n;
    let mut fallback = if missing { vec![[0_f32; 3]; n] } else { Vec::new() };
    let mut faces = mesh.faces.as_slice();
    while let Some(&(id, _)) = faces.first() {
        let group = groups.entry(id).or_default();
        while let Some(&(key, f)) = faces.first() {
            if key != id { break; }
            for i in f {
                let p = i as usize;
                if std::mem::replace(seen.get_mut(p)?, true) { continue; }
                used.push(i);
                for k in 0..3 {
                    let x = mesh.positions[p][k];
                    if !x.is_finite() { return None; }
                    lo[k] = lo[k].min(x);
                    hi[k] = hi[k].max(x);
                }
            }
            if missing {
                // Incomplete normal arrays still require face-order sums.
                let [a, b, c] = f.map(|i| mesh.positions[i as usize]);
                let u = [0, 1, 2].map(|k| b[k] - a[k]);
                let v = [0, 1, 2].map(|k| c[k] - a[k]);
                let cross = [0, 1, 2].map(|k| {
                    let (s, t) = ((k + 1) % 3, (k + 2) % 3);
                    u[s] * v[t] - u[t] * v[s]
                });
                for i in f {
                    if (i as usize) < mesh.normals.len() { continue; }
                    for k in 0..3 { fallback[i as usize][k] += cross[k]; }
                }
            }
            group.extend_from_slice(&f);
            faces = &faces[1..];
        }
    }
    Some(Shape { groups, lo, hi, fallback, used })
}
