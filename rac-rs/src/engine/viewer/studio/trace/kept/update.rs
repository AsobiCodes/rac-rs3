//! Update only admitted pieces whose placement changed in this buffer.
use super::{Piece, Slot, State, bounded_local, sound, world};

type Point = [f32; 3];

pub(super) fn piece(
    slot: &mut Slot,
    dst: &mut [Point],
    piece: &Piece,
    rows: &[Point; 3],
    origin: &Point,
    previous: Option<(&Slot, &[Point])>,
    at: [u64; 12],
) -> Option<()> {
    if slot.own.is_some() {
        // The local points passed sound() on admission. Their extrema tell
        // us whether its 450-unit shortcut still covers every component.
        return (bounded_local(&slot.low) && bounded_local(&slot.high)
            || sound(&piece.points, rows, origin))
        .then_some(());
    }

    // The other buffer can already hold this pose on a repeated field.
    // Its offset can differ after a hide, so read through its own slot.
    if let Some((old, pos)) = previous
        && old.era == slot.era
        && old.tie == slot.tie
        && old.state == State::In
        && old.own.is_none()
        && old.at == at
        && old.points.len() == dst.len()
        && let Some(src) = pos.get(old.points.clone())
    {
        dst.copy_from_slice(src);
        (slot.low, slot.high) = (old.low, old.high);
    } else {
        (slot.low, slot.high) = transform(dst, &piece.points, rows, origin)?;
    }
    Some(())
}

/// Keep the operation order of world() and the four lanes of wider().
/// A failed check discards the whole collection in follow().
fn transform(
    dst: &mut [Point],
    src: &[Point],
    rows: &[Point; 3],
    origin: &Point,
) -> Option<(Point, Point)> {
    if dst.len() != src.len() {
        return None;
    }
    let (out, tail) = dst.as_chunks_mut::<4>();
    let (input, rest) = src.as_chunks::<4>();
    let mut lo = [f32::INFINITY; 12];
    let mut hi = [f32::NEG_INFINITY; 12];
    let mut invalid = [false; 12];
    for (out, group) in out.iter_mut().zip(input) {
        let placed = group.map(|p| world(&p, rows, origin));
        *out = placed;
        for i in 0..12 {
            let x = placed[i / 3][i % 3];
            // This comparison rejects NaNs and infinities too.
            invalid[i] |= !(x.abs() <= 1e5);
            lo[i] = if x < lo[i] { x } else { lo[i] };
            hi[i] = if x > hi[i] { x } else { hi[i] };
        }
    }
    if invalid.into_iter().any(|bad| bad) {
        return None;
    }
    for (out, p) in tail.iter_mut().zip(rest) {
        *out = world(p, rows, origin);
    }
    for (i, &x) in tail.as_flattened().iter().enumerate() {
        if !x.is_finite() || x.abs() > 1e5 {
            return None;
        }
        lo[i] = lo[i].min(x);
        hi[i] = hi[i].max(x);
    }
    let (mut low, mut high) = super::NOTHING;
    for i in 0..12 {
        low[i % 3] = low[i % 3].min(lo[i]);
        high[i % 3] = high[i % 3].max(hi[i]);
    }
    Some((low, high))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: [Point; 3] = [[1., -0., 0.], [0., 1., 0.], [0., 0., 1.]];

    #[test]
    fn groups_and_tails_match_the_scalar_transform() {
        let src: [Point; 15] = std::array::from_fn(|i| [i as f32 - 7., -0., 2.5]);
        let rows = [[0.4, -0., -0.7], [-0.3, 0.9, 0.1], [1., -0., 0.2]];
        let origin = [12., -0., 0.75];
        for n in 3..=src.len() {
            let mut reference = Vec::new();
            assert!(super::super::place(
                &mut reference,
                src[..n].iter(),
                &rows,
                &origin,
                false
            ));
            let mut bounds = super::super::NOTHING;
            super::super::wider(&mut bounds, &reference);
            let mut dst = vec![[0.; 3]; n];
            let (lo, hi) = transform(&mut dst, &src[..n], &rows, &origin).unwrap();
            assert_eq!(lo.map(f32::to_bits), bounds.0.map(f32::to_bits));
            assert_eq!(hi.map(f32::to_bits), bounds.1.map(f32::to_bits));
            for (p, q) in dst.iter().zip(reference) {
                assert_eq!(p.map(f32::to_bits), q.map(f32::to_bits));
            }
        }
    }

    #[test]
    fn bad_points_in_either_part_force_rebuild() {
        let mut dst = [[0.; 3]; 5];
        for i in [0, 4] {
            let mut src = [[1e5; 3]; 5];
            assert!(transform(&mut dst, &src, &ROWS, &[0.; 3]).is_some());
            for value in [f32::NAN, f32::INFINITY, -100001.] {
                src[i][2] = value;
                assert!(transform(&mut dst, &src, &ROWS, &[0.; 3]).is_none());
            }
        }
    }
}
