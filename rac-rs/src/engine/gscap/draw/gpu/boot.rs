//! Coordinate startup with a capture already being opened by the render worker.
use super::{FREE, Gpu, OPENING, want};

// Called under OPENING. Boot may have published to FREE since the initial lookup.
pub(super) fn ready(idle: bool) -> Option<Box<Gpu>> {
    if crate::viewer::registry::enabled() && idle {
        FREE.lock().ok().and_then(|mut slot| slot.take())
    } else {
        None
    }
}

/// Seconds. The first start of a driver may build the kernels for the most of a minute.
const LIMIT:u64=90;

impl Gpu {
    pub(super) fn open(want: &str) -> Option<Box<Gpu>> {
        crate::viewer::registry::capture(|| Self::open_inner(want))
    }

    pub(crate) fn boot_capture() {
        // window_ready has published the device. Wait for an existing
        // prestart, or open directly if no sharp-HUD worker was requested.
        let mut opening=OPENING.lock().unwrap_or_else(|e|e.into_inner());
        // A driver that does not come back must not take the drawing thread along: the opening goes on, `take` draws the HUD on the processor until it ends.
        let start=std::time::Instant::now();
        while opening.as_ref().is_some_and(|h|!h.is_finished()) {
            if start.elapsed().as_secs()>=LIMIT {
                eprintln!("gscap gpu: the capture is not open after {LIMIT} s, the start goes on without it");
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let ready=opening.take().and_then(|h|h.join().ok().flatten());
        let ready=ready.or_else(||crate::viewer::registry::close_capture(||Self::open_inner(&want()?)));
        if let Some(g)=ready {
            *FREE.lock().unwrap_or_else(|e|e.into_inner())=Some(g);
        }
    }
}
