//! A single offscreen prefix on the existing encoder-finishing pool.
//! The present worker can be inside acquire at this point. It must not be
//! the one that waits for the head of the same frame.
use super::{Arc, Gate, GatedQueue, finish_job, Ordering};

struct Prefix(Arc<Gate>);

impl Drop for Prefix {
    fn drop(&mut self) {
        let gate = &self.0;
        let mut prefix = gate.lock.lock().unwrap_or_else(|e| e.into_inner());
        *prefix = false;
        gate.done.store(gate.issued.load(Ordering::Acquire), Ordering::Release);
        gate.pending.store(false, Ordering::Release);
        gate.cv.notify_all();
    }
}

impl GatedQueue {
    /// The render owner calls this after draining the preceding present.
    /// No commands after this encoder reference the window until acquire
    /// and the prefix have both completed. A direct queue use waits sooner.
    pub(in crate::viewer) fn offscreen(&self, encoder: wgpu::CommandEncoder) {
        let q = self.sync().clone();
        let gate = self.gate.clone();
        {
            let mut prefix = gate.lock.lock().unwrap_or_else(|e| e.into_inner());
            debug_assert!(!*prefix && !gate.pending.load(Ordering::Acquire));
            *prefix = true;
            gate.set();
        }
        let guard = Prefix(gate);
        finish_job(move || {
            let _guard = guard;
            let commands = encoder.finish();
            q.submit(Some(commands));
        });
    }

    pub(in crate::viewer) fn finish_offscreen(&self) {
        if self.gate.pending.load(Ordering::Acquire) {
            let _span = crate::viewer::profile::span("scene_join");
            self.gate.wait();
        }
    }
}
