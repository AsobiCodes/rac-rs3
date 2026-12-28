//! Adjacent writes may share a single slice of the arena.
use super::{Op, Sink};
use std::panic::{AssertUnwindSafe, catch_unwind};

pub(in crate::viewer) fn enabled() -> bool {
    crate::devtune::f32("submit_batch", 1.) > 0.5
}

fn aligned(offset: u64, len: usize) -> bool {
    len != 0
        && offset.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
        && (len as u64).is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
}

// Inspect the run before consuming anything. A failed plan leaves every write intact.
pub(super) fn extend<B: PartialEq, T>(
    first: &mut Op<B, T>,
    rest: &[Op<B, T>],
    sink: &impl Sink<B, T>,
) -> usize {
    let Op::Buf {
        buf,
        offset,
        at,
        len,
        ..
    } = first
    else {
        return 0;
    };
    if !matches!(rest.first(), Some(Op::Buf { .. })) || !aligned(*offset, *len) {
        return 0;
    }
    let plan = catch_unwind(AssertUnwindSafe(|| {
        let mut bytes = *len;
        let mut extra = 0;
        for op in rest {
            let Op::Buf {
                buf: next,
                offset: dst,
                at: src,
                len: n,
                ..
            } = op
            else {
                break;
            };
            if at.checked_add(bytes) != Some(*src)
                || offset.checked_add(bytes as u64) != Some(*dst)
                || !aligned(*dst, *n)
                || &*buf != next
            {
                break;
            }
            let Some(end) = dst.checked_add(*n as u64) else {
                break;
            };
            if end > sink.buffer_size(buf) {
                break;
            }
            let Some(total) = bytes.checked_add(*n) else {
                break;
            };
            bytes = total;
            extra += 1;
        }
        (bytes, extra)
    }));
    match plan {
        Ok((bytes, extra)) => {
            *len = bytes;
            extra
        }
        Err(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Pending, WriteList, tests::Rec};
    use super::*;

    #[test]
    fn off_keeps_separate_calls_and_a_handoff_breaks_the_run() {
        let p = Pending::default();
        p.write_buffer(&1, 0, &[1; 4]);
        p.write_buffer(&1, 4, &[2; 4]);
        let mut first = p.take_frame().unwrap();
        p.write_buffer(&1, 8, &[3; 4]);
        p.write_buffer(&1, 12, &[4; 4]);
        let rec = Rec::default();
        first.apply_mode(&rec, false, "test");
        p.take_frame().unwrap().apply_mode(&rec, true, "test");
        assert_eq!(
            rec.0.into_inner(),
            [
                (1, 0, vec![1; 4]),
                (1, 4, vec![2; 4]),
                (1, 8, [vec![3; 4], vec![4; 4]].concat()),
            ]
        );
    }

    #[test]
    #[cfg(panic = "unwind")]
    fn a_failed_plan_replays_both_original_writes_once() {
        struct Fail(Rec);
        impl Sink<u32, u32> for Fail {
            fn buffer_size(&self, _: &u32) -> u64 {
                panic!("plan failed")
            }
            fn buffer(&self, b: &u32, offset: u64, data: &[u8]) {
                self.0.buffer(b, offset, data);
            }
            fn texture(&self, _: &u32, _: &super::super::TexMeta, _: &[u8]) {
                unreachable!()
            }
        }
        let mut list = WriteList::default();
        list.push_buffer(1, 0, &[1; 4]);
        list.push_buffer(1, 4, &[2; 4]);
        let sink = Fail(Rec::default());
        list.apply_mode(&sink, true, "test");
        assert_eq!(
            sink.0.0.into_inner(),
            [(1, 0, vec![1; 4]), (1, 4, vec![2; 4])]
        );
    }

    #[test]
    fn only_aligned_neighbours_in_both_spaces_merge() {
        let mut list = WriteList::<u32, u32>::default();
        for (buf, off, n) in [
            (1, 0, 4),
            (1, 4, 8),
            (1, 12, 4),
            (1, 20, 4),
            (1, 20, 4),
            (2, 24, 4),
            (2, 28, 2),
            (2, 30, 2),
            (2, 32, 4),
        ] {
            list.push_buffer(buf, off, &vec![off as u8; n]);
        }
        let rec = Rec::default();
        list.apply_mode(&rec, true, "test");
        assert_eq!(
            rec.0.into_inner(),
            [
                (1, 0, [vec![0; 4], vec![4; 8], vec![12; 4]].concat()),
                (1, 20, vec![20; 4]),
                (1, 20, vec![20; 4]),
                (2, 24, vec![24; 4]),
                (2, 28, vec![28; 2]),
                (2, 30, vec![30; 2]),
                (2, 32, vec![32; 4]),
            ]
        );
    }

    #[test]
    fn cancelled_texture_leaves_a_hole_and_owned_writes_are_barriers() {
        let p = Pending::default();
        p.write_buffer(&1, 0, &[1; 4]);
        p.write_texture(&2, super::super::tests::meta(0), &[9; 4]);
        p.write_buffer(&1, 4, &[2; 4]);
        p.write_owned(&1, 8, vec![3; 4]);
        p.write_buffer(&1, 12, &[4; 4]);
        assert_eq!(p.cancel_textures(|_| true), 1);
        let rec = Rec::default();
        p.take().unwrap().apply_mode(&rec, true, "test");
        assert_eq!(
            rec.0.into_inner(),
            [
                (1, 0, vec![1; 4]),
                (1, 4, vec![2; 4]),
                (1, 8, vec![3; 4]),
                (1, 12, vec![4; 4]),
            ]
        );
    }

    #[test]
    fn invalid_tail_and_overflow_keep_the_valid_prefix() {
        struct Short;
        impl Sink<u32, u32> for Short {
            fn buffer_size(&self, _: &u32) -> u64 {
                4
            }
            fn buffer(&self, _: &u32, _: u64, _: &[u8]) {}
            fn texture(&self, _: &u32, _: &super::super::TexMeta, _: &[u8]) {}
        }
        let mut list = WriteList::default();
        list.push_buffer(1, 0, &[1; 4]);
        list.push_buffer(1, 4, &[2; 4]);
        let (first, rest) = list.ops.split_first_mut().unwrap();
        assert_eq!(extend(first, rest, &Short), 0);
        if let Op::Buf { offset, .. } = first {
            *offset = u64::MAX - 3;
        }
        assert_eq!(extend(first, rest, &Rec::default()), 0);
    }
}
