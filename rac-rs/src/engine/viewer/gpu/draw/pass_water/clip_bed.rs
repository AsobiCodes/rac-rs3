//! Homogeneous half-spaces for ordinary lava quads. Each pair of triangles
//! can be outside a different plane. A mixed or marginal quad keeps the bed.
pub(super) fn outside(vp: &[[f32; 4]; 4], vertices: &[[f32; 3]]) -> bool {
    !vertices.is_empty()
        && vertices.len() % 4 == 0
        && vertices.chunks_exact(4).all(|quad| {
            let mut common = 31u8;
            for &[x, y, z] in quad {
                let mut p = [0f32; 3];
                let mut scale = 0f32;
                for (j, k) in [0, 1, 3].into_iter().enumerate() {
                    let terms = [x * vp[0][k], y * vp[1][k], z * vp[2][k], vp[3][k]];
                    p[j] = terms.iter().sum();
                    scale += terms.iter().map(|t| t.abs()).sum::<f32>();
                }
                if !scale.is_finite() || !p.iter().all(|v| v.is_finite()) {
                    return false;
                }
                let [x, y, w] = p;
                let eps = 0.01 + scale * 1e-5;
                let mut mask = 0;
                for (bit, d) in [w, w + x, w - x, w + y, w - y].into_iter().enumerate() {
                    if d.is_finite() && d < -eps {
                        mask |= 1u8 << bit;
                    }
                }
                common &= mask;
            }
            common != 0
        })
}
pub(super) fn report(flow: u32, quads: usize, outside: bool, plane: bool) {
    if crate::viewer::passtime::draw_cost::enabled() {
        eprintln!("s09 liquid flow={flow} quads={quads} outside={outside} plane={plane}");
    }
}
