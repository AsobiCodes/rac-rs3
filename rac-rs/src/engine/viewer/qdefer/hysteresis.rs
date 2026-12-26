//! S08. A small present-side list can alternate with large geometry writes.
//! Keep a bounded byte arena until it has stayed small for 16 uses. Never
//! retain frame contents or change the trim policy for oversized loads.
use std::sync::OnceLock;

pub(super) fn defer(cap: usize, used: usize, small: &mut u8) -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    if cap <= super::TRIM_ABOVE || cap > (16 << 20) ||
        !*ON.get_or_init(|| std::env::var("RAC_S08_KEEP_WRITES").as_deref() == Ok("1")) {
        *small = 0;
        return false;
    }
    if cap <= used.saturating_mul(4) {
        *small = 0;
        return false;
    }
    *small = small.saturating_add(1);
    *small < 16
}
