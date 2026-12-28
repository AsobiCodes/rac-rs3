//! A skipped draw has no consumers. Stage its buffers now and let the next submit carry them.
use super::{Pending, WriteList, batch};
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_BYTES: usize = 2 << 20;
const MAX_CALLS: usize = 512;

#[derive(Default)]
pub(super) struct Settlement {
    // A raw queue user may already have staged an unknown amount.
    occupied: AtomicBool,
}

impl Settlement {
    fn share<B, T>(&self, list: &WriteList<B, T>) -> bool {
        list.tex_ops == 0
            && list.ops.len() <= MAX_CALLS
            && list.data.len().saturating_add(list.own_bytes) <= MAX_BYTES
            && !self.occupied.swap(true, Ordering::Relaxed)
    }
}

impl<B: Clone, T: Clone> Pending<B, T> {
    pub(in crate::viewer) fn raw_access(&self) {
        self.settlement.occupied.store(true, Ordering::Relaxed);
    }

    pub(in crate::viewer) fn submitting(&self) {
        self.settlement.occupied.store(false, Ordering::Relaxed);
    }

    pub(in crate::viewer) fn take_frame(&self) -> Option<WriteList<B, T>> {
        let list = self.take();
        self.submitting();
        list
    }

    pub(in crate::viewer) fn share_submit(&self, list: &WriteList<B, T>) -> bool {
        batch::enabled()
            && crate::devtune::f32("submit_skip", 1.) > 0.5
            && self.settlement.share(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::qdefer::tests::meta;

    #[test]
    fn only_one_small_buffer_list_between_submits() {
        let p = Pending::<u32, u32>::default();
        p.write_buffer(&1, 0, &[2; 4]);
        let list = p.take().unwrap();
        assert!(p.settlement.share(&list));
        assert!(!p.settlement.share(&list));
        p.submitting();
        p.raw_access();
        assert!(!p.settlement.share(&list));
        assert!(p.take_frame().is_none());
        assert!(p.settlement.share(&list));
    }

    #[test]
    fn textures_large_lists_and_many_calls_force_a_submit() {
        let p = Pending::<u32, u32>::default();
        p.write_texture(&1, meta(0), &[1; 4]);
        assert!(!p.settlement.share(&p.take().unwrap()));
        p.write_owned(&1, 0, vec![7; MAX_BYTES + 4]);
        assert!(!p.settlement.share(&p.take().unwrap()));
        for _ in 0..=MAX_CALLS {
            p.write_buffer(&1, 0, &[9; 4]);
        }
        assert!(!p.settlement.share(&p.take().unwrap()));
    }
}
