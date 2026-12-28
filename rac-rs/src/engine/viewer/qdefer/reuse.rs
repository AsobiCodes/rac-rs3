//! Bound retained storage separately from writes still needed by the GPU.
use super::{WriteList, batch};

pub(super) const LIST_BYTES: usize = 128 << 20;
pub(super) const SCRATCH_BYTES: usize = 64 << 20;

pub(super) fn bounded() -> bool {
    batch::enabled() && crate::devtune::f32("submit_reuse", 1.) > 0.5
}

fn bytes<T>(v: &Vec<T>) -> usize {
    v.capacity().saturating_mul(size_of::<T>())
}

impl<B, T> WriteList<B, T> {
    pub(super) fn storage(&self) -> usize {
        bytes(&self.data)
            .saturating_add(bytes(&self.ops))
            .saturating_add(bytes(&self.spent))
            .saturating_add(bytes(&self.spent_tex))
    }
}

pub(super) fn fits(limit: usize, new: usize, mut kept: impl Iterator<Item = usize>) -> bool {
    let Some(left) = limit.checked_sub(new) else {
        return false;
    };
    kept.try_fold(left, usize::checked_sub).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charge_capacity_including_empty_op_storage() {
        let mut list = WriteList::<u32, u32>::default();
        list.ops.reserve(20);
        list.data.reserve(100);
        assert!(list.storage() > list.data.capacity());
        assert!(fits(
            LIST_BYTES,
            LIST_BYTES - list.storage(),
            [list.storage()].into_iter()
        ));
        assert!(!fits(SCRATCH_BYTES, 1, [SCRATCH_BYTES].into_iter()));
        assert!(!fits(SCRATCH_BYTES, usize::MAX, std::iter::empty()));
    }
}
