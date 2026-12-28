//! A held LOD can reuse directions only while its linear transform is identical.
use super::super::pack_feed::affine_point;
use crate::viewer::Vertex;
use crate::viewer::tiegpu::{Move, Placement, Q_MIN, TieHome, dom};
use std::ops::Range;

const ROW_BYTES: usize = 1 << 20;

fn same_axes(a: &[f64; 12], b: &[f64; 12]) -> bool {
    (0..9).all(|k| a[k].is_finite() && a[k].to_bits() == b[k].to_bits())
}

/// Keep the double-precision mirror. Only use the shorter shader expression
/// when it rounds identically on every lane, including signed zeros.
pub(in crate::viewer::gpu) fn translate(
    home: &TieHome,
    lod: usize,
    q: f32,
    base: &mut [[f32; 3]],
    morph: &[[f32; 3]],
    verts: &mut [Vertex],
) -> Option<Placement> {
    let old = home.placed[lod]?;
    if !same_axes(&old, &home.want) {
        return None;
    }
    let shift = std::array::from_fn(|k| home.want[9 + k] as f32);
    let mut exact = home.gpu_ok[lod]
        && (q == 0.0 || (Q_MIN..=1.0).contains(&q))
        && shift.iter().all(|&x| dom(x));
    for j in 0..base.len() {
        let file = home.base[lod][j];
        base[j] = affine_point(&home.want, file);
        let pos = crate::ties::morphed(base[j], morph[j], q);
        verts[j].pos = pos;
        if exact {
            // Both addends are in dom, so cancellation leaves zero or
            // at least 2^-83. The following morph sum stays normal too.
            let p = std::array::from_fn(|k| file[k] + shift[k]);
            let gpu = crate::ties::morphed(p, home.morph[lod][j], q);
            exact = gpu.map(f32::to_bits) == pos.map(f32::to_bits);
        }
    }
    Some(if exact {
        Placement::Shift(shift, q)
    } else {
        Placement::Positions
    })
}

/// Transfer ownership only after matching the complete ordered write list.
pub(in crate::viewer::gpu) fn stage(
    moves: &mut Vec<Move>,
    writes: &mut Vec<Range<usize>>,
    ranges: &[Range<usize>],
    modes: &[Option<Placement>],
) {
    let rows = ranges
        .iter()
        .zip(modes)
        .filter_map(|(r, p)| p.map(|p| (r.clone(), p)));
    if !moves.is_empty()
        || writes.len() > ROW_BYTES / size_of::<Move>()
        || !rows.clone().map(|(r, _)| r).eq(writes.iter().cloned())
        || moves.try_reserve_exact(writes.len()).is_err()
    {
        return;
    }
    moves.extend(rows);
    writes.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::gpu::pack_feed::{affine_dir, normal_matrix, turn_normal};

    const ID: [f64; 12] = [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.];

    fn home() -> TieHome {
        TieHome {
            base: std::array::from_fn(|_| vec![[1., 2., 3.]]),
            morph: std::array::from_fn(|_| vec![[0.5, 0., -1.]]),
            normal: std::array::from_fn(|_| vec![[1., 0., 0.]]),
            cull: crate::ties::TieCull {
                centre: [0.; 3],
                radius: 1.,
                dist: 0.,
                lod: [0.; 3],
                occ: (0, 0),
            },
            boxes: [None; 3],
            gpu_ok: [true; 3],
            want: ID,
            nrm: normal_matrix(&ID),
            placed: [Some(ID), None, None],
        }
    }

    fn vertex() -> Vertex {
        Vertex {
            pos: [100.; 3],
            normal: [1., 0., 0.],
            colour: [0.25, 0.5, 1., -2.],
            uv: [0.5; 2],
            light: [0., 1., 2., -3.],
        }
    }

    #[test]
    fn translation_uses_originals_and_preserves_ice() {
        let mut h = home();
        let mut v = [vertex()];
        let mut base = [[999.; 3]];
        for x in [32., -4., 0.25, 32.] {
            h.want[9] = x;
            let mode = translate(&h, 0, 0.5, &mut base, &h.morph[0], &mut v);
            assert_eq!(mode, Some(Placement::Shift([x as f32, 0., 0.], 0.5)));
            assert_eq!(base[0], [1. + x as f32, 2., 3.]);
            let mut reference = vertex();
            reference.pos = [1.25 + x as f32, 2., 2.5];
            assert_eq!(bytemuck::bytes_of(&v[0]), bytemuck::bytes_of(&reference));
            h.placed[0] = Some(h.want);
        }
    }

    #[test]
    fn rounded_shift_and_unsafe_domains_use_packed_positions() {
        let mut h = home();
        let mut base = [[0.; 3]];
        let mut v = [vertex()];
        h.want[9] = -1. + 2.0f64.powi(-30);
        let mode = translate(&h, 0, 0., &mut base, &h.morph[0], &mut v);
        assert_eq!(mode, Some(Placement::Positions));
        assert_eq!(v[0].pos[0].to_bits(), 2.0f32.powi(-30).to_bits());
        h.want[9] = 4.;
        let packed = Some(Placement::Positions);
        let run = |h: &TieHome, q| translate(h, 0, q, &mut [[0.; 3]], &h.morph[0], &mut [vertex()]);
        assert_eq!(run(&h, Q_MIN * 0.5), packed);
        h.gpu_ok[0] = false;
        assert_eq!(run(&h, 0.), packed);
    }

    #[test]
    fn signed_zero_in_the_file_is_not_a_free_translation() {
        let mut h = home();
        h.base[0][0][0] = -0.;
        h.morph[0][0][0] = -0.;
        h.want[9] = -0.;
        let m = [affine_dir(&h.want, h.morph[0][0])];
        let mut v = [vertex()];
        let mode = translate(&h, 0, 0., &mut [[0.; 3]], &m, &mut v);
        assert_eq!(mode, Some(Placement::Positions));
        assert_eq!(v[0].pos[0].to_bits(), 0);
    }

    #[test]
    fn only_a_previously_placed_identical_basis_reuses_directions() {
        let mut h = home();
        let mut v = [vertex()];
        let mut b = [[0.; 3]];
        let mut m = [[0.; 3]];
        assert_eq!(translate(&h, 1, 0., &mut b, &m, &mut v), None);
        h.want[1] = -0.;
        assert_eq!(translate(&h, 0, 0., &mut b, &m, &mut v), None);
        h.want[..6].copy_from_slice(&[0., 1., 0., -1., 0., 0.]);
        assert_eq!(translate(&h, 0, 0., &mut b, &m, &mut v), None);
        h.placed[0] = Some(h.want);
        m[0] = affine_dir(&h.want, h.morph[0][0]);
        v[0].normal = turn_normal(&normal_matrix(&h.want), h.normal[0][0]);
        h.want[9] = 10.;
        let mode = translate(&h, 0, 0.5, &mut b, &m, &mut v);
        assert_eq!(mode, Some(Placement::Positions));
        assert_eq!(v[0].pos, [8., 1.25, 2.5]);
        assert_eq!(v[0].normal, [0., 1., 0.]);
    }

    #[test]
    fn staging_skips_colour_jobs_and_rejects_an_incomplete_match() {
        let mut moves = Vec::new();
        let mut writes = vec![3..5, 7..9];
        let ranges = [3..5, 5..7, 7..9];
        let p = Placement::Positions;
        stage(&mut moves, &mut writes, &ranges, &[Some(p), None, None]);
        assert_eq!(writes, [3..5, 7..9]);
        assert!(moves.is_empty());
        stage(&mut moves, &mut writes, &ranges, &[Some(p), None, Some(p)]);
        assert!(writes.is_empty());
        assert_eq!(moves, [(3..5, p), (7..9, p)]);
    }
}
