//! S08. Thread-local work on the frame CSV clock, including intervals that
//! cross a present. No periodic flush from here (flush itself is measured).
use super::{Instant, OnceLock, SINK};
use crate::viewer::profile::thread_cycles;
use std::fmt::Write;

#[inline]
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    super::on() && *ON.get_or_init(|| std::env::var("RAC_S08_EVENTS").as_deref() == Ok("1"))
}

pub(crate) struct Event<'a> {
    kind: &'a str,
    detail: &'a str,
    count: usize,
    begin: Instant,
    cycles: u64,
}

#[must_use]
pub(crate) fn event<'a>(kind: &'a str, detail: &'a str, count: usize) -> Option<Event<'a>> {
    enabled().then(|| Event { kind, detail, count, begin: Instant::now(), cycles: thread_cycles() })
}

impl Drop for Event<'_> {
    fn drop(&mut self) {
        let end = Instant::now();
        let cycles = thread_cycles().wrapping_sub(self.cycles);
        let Some(s) = SINK.get() else { return };
        let thread = std::thread::current();
        let mut sink = s.lock().unwrap_or_else(|e| e.into_inner());
        let start = self.begin.saturating_duration_since(sink.t0).as_secs_f64() * 1e3;
        let duration = end.duration_since(self.begin).as_secs_f64() * 1e3;
        let _ = writeln!(sink.buf, "Z {start:.3} {duration:.3} {cycles} {} {} {:?} {:?} {:?}",
            self.kind, self.count, thread.id(), thread.name(), self.detail);
    }
}

/// First request for a named GPU pass on each recording thread, not proof of a draw.
pub(crate) fn pass(label: &str) {
    if !enabled() { return; }
    thread_local! {
        static SEEN: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
    }
    SEEN.with(|set| {
        let mut set = set.borrow_mut();
        if set.len() < 1024 && !set.contains(label) {
            set.insert(label.to_owned());
            drop(event("first_pass", label, 1));
        }
    });
}
