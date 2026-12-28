//! The index budget for all live instances is distinct from the per-mesh
//! guard in apron and in the importer. A repeated model needs another set of
//! draw indices even when its source mesh and page records are shared.
use super::EXTRA_I;

pub(super) fn capacity(d:&wgpu::Device, prefix:u32) -> usize {
    let chunks = crate::devtune::f32("cast_room", 1.).clamp(1.,3.) as usize;
    if chunks < 2 || std::env::var("RAC_RENDER_TIER").as_deref()!=Ok("high")
        || std::env::var_os("RAC_E28_TAP").is_some()
        || !crate::vram::now().is_some_and(|c|c.budget>=10_000_000_000 &&
            c.budget.saturating_sub(c.used)>=1_000_000_000)
    {return EXTRA_I;}
    let limits=d.limits();
    let max=limits.max_buffer_size.min(limits.max_storage_buffer_binding_size as u64);
    let room=EXTRA_I*chunks;
    let Some(end)=prefix.checked_add(room as u32) else {return EXTRA_I};
    if u64::from(end)*4>max {return EXTRA_I;}
    eprintln!("winner: live index budget {room} after {prefix} fixed indices");
    room
}

// Compare the same live list to the former budget. These counters describe
// CPU admission only, not how much geometry survives visibility or costs.
#[derive(Default)]
pub(super) struct Counts {
    frames:u64, changed:u64, overflow:u64, peak:usize,
}
impl Counts {
    pub(super) fn record(&mut self, requests:usize, original_rejects:u64) {
        self.frames+=1;
        self.changed+=u64::from(original_rejects>0);
        self.overflow+=original_rejects;
        self.peak=self.peak.max(requests);
        if self.frames%300==0 {
            eprintln!("winner: admitted indices frames={} over_old_limit={} old_slot_rejects={} peak={}",
                self.frames,self.changed,self.overflow,self.peak);
        }
    }
}
