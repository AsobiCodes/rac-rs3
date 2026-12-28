//! Run one ordered CPU geometry append beside the renderer's prop uploads.
//! The caller finishes selection and clear on the render thread. The scoped
//! task borrows only the trace, never the GPU owner or its queue.
use super::Trace;
use crate::viewer::{Gpu, bgpool, profile, studio::tap28};

fn eligible(trace: &Trace) -> bool {
    cfg!(panic = "unwind")
        && crate::devtune::f32("trace_beside", 0.) > 0.5
        && bgpool::local_frame_threads() >= 2
        && !crate::quit::requested() && !crate::viewer::metalpipe::boot::groups::stopped()
        && !crate::splitview::two_passes()
        && !crate::serve::on()
        && trace.meter.is_none() && trace.replay_room.is_none()
        && !trace.profile_roles() && !tap28::enabled() && tap28::replay_field().is_none()
        && crate::devtune::f32("ray_shell", 0.) < 0.5
        && crate::devtune::f32("studio_capture", 0.) == 0.
        && crate::devtune::f32("moved_check", 0.) < 0.5
        && crate::devtune::f32("ray_lists", 0.) < 0.5
        && !crate::viewer::gpuskin::check::on()
        && std::env::var_os("RAC_GPU_PASSES").is_none()
}

// Drop runs on the owner after in_place_scope has joined its task, including
// when either closure unwinds. The Trace and its GPU allocations are never
// destroyed by the task. Its only writes are to CPU geometry and bookkeeping.
struct Loan<'a> {
    gpu: &'a mut Gpu,
    trace: Option<Trace>,
}

impl Drop for Loan<'_> {
    fn drop(&mut self) {
        self.gpu.metalenv.studio.trace = self.trace.take();
    }
}

impl Gpu {
    /// Append the already selected geometry, then return with both halves
    /// complete. `append` must only call the CPU append methods. With its
    /// second argument true, it must omit the optional ray-shell lookup
    /// (eligibility proved it off). `owner` is limited to work independent
    /// of studio trace state and must never change scenes or draw a frame.
    pub fn trace_beside(&mut self, allow: bool, append: impl FnOnce(&mut Trace, bool) + Send,
        owner: impl FnOnce(&mut Gpu)) {
        let Some(trace) = self.metalenv.studio.trace.as_mut() else { return owner(self) };
        if !allow || !eligible(trace) {
            append(trace, false);
            return owner(self);
        }
        let trace = self.metalenv.studio.trace.take();
        let mut loan = Loan { gpu: self, trace };
        let trace = loan.trace.as_mut().unwrap();
        let gpu = &mut *loan.gpu;
        let mut elapsed = None;
        let work = || {
            let start = profile::on().then(std::time::Instant::now);
            append(trace, true);
            elapsed = start.map(|s| s.elapsed());
        };
        let join = rayon::in_place_scope(|scope| {
            scope.spawn(move |_| work());
            owner(gpu);
            profile::span("tr_join")
        });
        drop(join);
        drop(loan);
        if let Some(t) = elapsed {
            profile::span_add("tr_append", t.as_secs_f32() * 1000.);
        }
    }
}
