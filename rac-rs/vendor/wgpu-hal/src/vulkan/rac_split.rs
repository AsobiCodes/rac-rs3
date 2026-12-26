//! rac-rs: how long naga (WGSL module -> SPIR-V) and the driver (vkCreate*Pipelines) worked, over all threads, in nanoseconds.
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub static SPIRV: AtomicU64 = AtomicU64::new(0);
pub static DRIVER: AtomicU64 = AtomicU64::new(0);

pub(super) struct Clock(std::time::Instant, &'static AtomicU64);
pub(super) fn clock(to: &'static AtomicU64) -> Clock {
    Clock(std::time::Instant::now(), to)
}
impl Drop for Clock {
    fn drop(&mut self) {
        self.1.fetch_add(self.0.elapsed().as_nanos() as u64, Relaxed);
    }
}
