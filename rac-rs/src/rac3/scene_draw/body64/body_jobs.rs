//! Private body preparation and window publication.
mod materials;
mod pack;
mod queue;
mod recipe;
#[cfg(test)]
mod tests;

use super::super::{BUILT, MobyClass, MobyRec, Props, RamClass, lease::Stamp};
use super::{Epoch, Offer, Picture, Priority, enabled};
use rac_engine::viewer::{
    Gpu,
    gpu::plan64::{self, Batch, Layout, Lease, Redraw, Source, Stale},
};
use std::sync::{
    Arc, Weak,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

pub(in crate::scene_draw) use materials::page_fits;
pub(super) const WIRED: bool = true;

pub(crate) fn offer(src: Offer) -> bool {
    if !enabled() || !src.epoch.live() {
        return false;
    }
    let epoch = src.epoch.clone();
    epoch.attempt(|| queue::push(src)).unwrap_or(false)
}

pub(super) fn refused(epoch: &Epoch, c: &RamClass) -> bool {
    queue::refused(epoch, c)
}

pub(super) fn discard(epoch: &Epoch) {
    queue::discard(epoch);
}

struct Work {
    base: Layout,
    lease: Lease,
    offers: Vec<Arc<Offer>>,
    seed: pack::Seed,
    since: Instant,
}

struct Ready {
    source: Source,
    batch: Batch,
    patch: pack::Patch,
    draws: Vec<recipe::Draw>,
    offers: Vec<Arc<Offer>>,
    since: Instant,
    pin: Weak<Picture>,
    retire: bool,
    failed: Option<stats::Site>,
    idle: u16,
    installed: Arc<Installed>,
}

struct Installed {
    slots: Vec<(usize, Weak<MobyClass>)>,
    _memory: plan64::Charge,
}

struct Warm {
    base: Layout,
    offer: Arc<Offer>,
    draft: pack::Draft,
}

use plan64::why as stats;

fn why<T>(at: &'static str, line: u32) -> Option<T> {
    stats::note(at, line);
    None
}

const SCRATCH: usize = 24 << 20;

fn pressure() -> bool {
    plan64::HOST.used() > (128 << 20) - SCRATCH
}

// The small speculative shelf is local to the builder and charged through Draft.
fn trim(warm: &mut Vec<Warm>) {
    warm.retain(|w| w.base.epoch.live());
    if pressure() {
        warm.clear();
    }
}

fn build(work: Work, warm: &mut Vec<Warm>) -> Option<Box<Ready>> {
    let Work {
        base,
        lease,
        offers,
        seed,
        since,
    } = work;
    let first = offers.first()?;
    stats::unit(first.class.hdr);
    warm.retain(|w| base.accepts(&w.base));
    if first.priority == Priority::Ahead {
        if warm.len() >= 4 {
            warm.remove(0);
        }
        let draft = seed.prepare(&offers)?;
        if base.epoch.live() {
            warm.push(Warm {
                base,
                offer: first.clone(),
                draft,
            });
        }
        return None;
    }
    let cached = if offers.len() == 1 {
        warm.iter()
            .position(|w| queue::same_model(&w.offer, first) && w.draft.materials.current())
            .map(|i| warm.swap_remove(i).draft)
    } else {
        None
    };
    warm.clear();
    let mut draft = match cached {
        Some(d) => d,
        None => seed.prepare(&offers)?,
    };
    if !base.epoch.live() || !enabled() {
        return why("build", line!());
    }
    static SERIAL: AtomicU64 = AtomicU64::new(1);
    let serial = SERIAL
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .ok()?;
    let (source, draws) = recipe::plan(&mut draft, &offers, base, serial)?;
    if !source.base.epoch.live() {
        return why("build", line!());
    }
    let patch = pack::Patch::finish(draft)?;
    if !source.base.epoch.live() || !patch.materials.current() {
        return why("build", line!());
    }
    let memory = plan64::HOST
        .reserve(128 + source.changes.len() * 32)
        .or_else(|| why("installed_host", line!()))?;
    let slots = source
        .changes
        .iter()
        .filter_map(|s| Some((s.index, Arc::downgrade(&s.body.as_ref()?.1))))
        .collect();
    let installed = Arc::new(Installed {
        slots,
        _memory: memory,
    });
    let batch = plan64::cook(&source, lease).ok()?;
    if !patch.materials.current() || !offers.iter().all(|o| o.images.iter().all(|i| i.current())) {
        return why("build", line!());
    }
    stats::prepared(offers.len());
    Some(Box::new(Ready {
        source,
        batch,
        patch,
        draws,
        offers,
        since,
        pin: Weak::new(),
        retire: false,
        failed: None,
        idle: 0,
        installed,
    }))
}

#[derive(Default)]
pub(in crate::scene_draw) struct Window {
    layout: Option<Layout>,
    packet: Option<u64>,
    worst_swap: Duration,
    worst_return: Duration,
    worst_lease: Duration,
    misses: u64,
    last_miss: Option<u64>,
    late_units: Vec<u32>,
    low: std::collections::HashSet<(u32, u32)>,
    over: u64,
    bytes: u64,
    installed: Option<Arc<Installed>>,
}

impl Window {
    pub(in crate::scene_draw) fn installed(&self, slot: usize, c: &Arc<MobyClass>) -> bool {
        self.installed.as_ref().is_some_and(|a| {
            a.slots
                .binary_search_by_key(&slot, |s| s.0)
                .is_ok_and(|i| std::ptr::eq(a.slots[i].1.as_ptr(), Arc::as_ptr(c)))
        })
    }

    pub(in crate::scene_draw) fn preparing(&self, c: &Arc<RamClass>) -> bool {
        self.layout
            .as_ref()
            .is_some_and(|base| base.epoch.live() && queue::preparing(&base.epoch, c))
    }

    pub(in crate::scene_draw) fn changed(&mut self) {
        if let Some(layout) = &mut self.layout {
            layout.changed();
            queue::invalidate(layout);
        }
    }

    pub(in crate::scene_draw) fn choices(
        &mut self,
        cast: &rac_engine::viewer::studio::Casting,
        list: &[MobyRec],
    ) {
        self.low.clear();
        for m in list {
            let alt = crate::studio::alias(m.class);
            if cast.has(alt) && !cast.applies(alt, m.addr) && !m.additive && m.alpha >= 64 {
                self.low.insert((m.class, m.addr));
            }
        }
    }

    pub(in crate::scene_draw) fn miss(&mut self, field: u64, class: u32) {
        if !stats::on() || !self.layout.as_ref().is_some_and(|l| l.epoch.live()) {
            return;
        }
        if self.last_miss.replace(field) != Some(field) {
            self.late_units.clear();
        }
        let unit = if crate::visor::is(class) {
            class & !0x0600_0000
        } else {
            class & !0x0200_0000
        };
        if unit != 0 && !self.late_units.contains(&unit) {
            self.late_units.push(unit);
            self.misses += 1;
            stats::late();
        }
    }

    fn begin(&mut self, pin: &Picture) -> bool {
        if self.layout.as_ref().is_none_or(|l| !l.epoch.same(&pin.epoch)) {
            *self = Self {
                layout: Some(Layout::new(pin.epoch.clone())),
                ..Self::default()
            };
        }
        self.packet.replace(pin.packet) != Some(pin.packet)
    }
}

pub(in crate::scene_draw) fn service(
    g: &mut Gpu,
    p: &mut Props,
    pin: Option<&Arc<Picture>>,
    list: &[MobyRec],
    eye: Option<[f32; 3]>,
    staging: bool,
    stamp: Stamp<'_>,
) {
    let Some(pin) = pin else {
        p.jobs.installed = None;
        if p.jobs.packet.take().is_some() {
            p.jobs.changed();
        }
        return;
    };
    let start = Instant::now();
    let mut frame = Redraw::begin();
    p.jobs.installed = None;
    let epoch = &pin.epoch;
    let _ = epoch.attempt(|| {
        let fresh = p.jobs.begin(pin);
        if let Some(mut out) = queue::poll() {
            if let Some(item) = &mut out.item {
                stats::unit(item.offers[0].class.hdr);
                let before = frame.remaining();
                let result = item.advance(g, p, pin, list, eye, &mut frame, fresh && !staging, stamp);
                match result {
                    Ok(true) => item.retire = true,
                    Ok(false) if before != frame.remaining() => item.idle = 0,
                    Ok(false) if item.idle < 60 => item.idle += 1,
                    _ => {
                        if result.is_ok() {
                            stats::note("upload_timeout", line!());
                        }
                        item.retire = true;
                        item.pin = Weak::new();
                        if p.jobs
                            .layout
                            .as_ref()
                            .is_some_and(|l| l.accepts(&item.source.base))
                            && item.offers.iter().all(|o| o.images.iter().all(|i| i.current()))
                        {
                            item.failed = Some(stats::last());
                        }
                    }
                }
            }
            let t = Instant::now();
            drop(out);
            let elapsed = t.elapsed();
            if elapsed < plan64::FRAME_TIME {
                p.jobs.worst_return = p.jobs.worst_return.max(elapsed);
            }
        } else if let Some(base) = &p.jobs.layout {
            let tick = Instant::now();
            let cost = p.jobs.worst_lease.max(Duration::from_micros(1));
            if queue::start(g, p, base, &frame, cost) {
                let elapsed = tick.elapsed();
                if elapsed < plan64::FRAME_TIME {
                    p.jobs.worst_lease = p.jobs.worst_lease.max(elapsed);
                }
            }
        }
    });
    let sent = plan64::FRAME_BYTES - frame.remaining();
    p.jobs.bytes = p.jobs.bytes.saturating_add(sent as u64);
    let elapsed = start.elapsed();
    stats::window(elapsed);
    if elapsed > plan64::FRAME_TIME {
        p.jobs.over += 1;
        if stats::on() && p.jobs.over.is_power_of_two() {
            eprintln!(
                "body_jobs overruns={} elapsed_us={} sent={} host={}",
                p.jobs.over,
                elapsed.as_micros(),
                p.jobs.bytes,
                plan64::HOST.used()
            );
        }
    }
    rac_engine::viewer::profile::span_add("body_jobs", elapsed.as_secs_f32() * 1000.);
}

impl Ready {
    fn advance(
        &mut self,
        g: &mut Gpu,
        p: &mut Props,
        pin: &Arc<Picture>,
        list: &[MobyRec],
        eye: Option<[f32; 3]>,
        frame: &mut Redraw,
        fresh: bool,
        stamp: Stamp<'_>,
    ) -> Result<bool, Stale> {
        let layout = p.jobs.layout.as_ref().ok_or(Stale)?;
        if !layout.accepts(&self.source.base)
            || !self.patch.materials.current()
            || !self.offers.iter().all(|o| o.images.iter().all(|i| i.current()))
        {
            {
                why::<()>("advance", line!());
                return Err(Stale);
            }
        }
        self.pin = Arc::downgrade(pin);
        if !plan64::uploads(g, &mut self.batch, layout, frame)? || !fresh {
            {
                why::<()>("advance_wait", line!());
                return Ok(false);
            }
        }
        if self
            .offers
            .iter()
            .any(|o| o.field > pin.sample && (!o.current(pin) || !recipe::records_match(o, &pin.records)))
        {
            {
                why::<()>("advance_wait", line!());
                return Ok(false);
            }
        }
        let pack_cost = p
            .jobs
            .worst_swap
            .max(self.patch.cost)
            .saturating_add(p.jobs.worst_return);
        if pack_cost >= plan64::FRAME_TIME {
            return Err(stats::stale("pack_time"));
        }
        if !frame.fits(pack_cost) {
            {
                why::<()>("advance_wait", line!());
                return Ok(false);
            }
        }
        if !recipe::selected(
            p,
            g,
            pin,
            list,
            eye,
            &self.offers,
            &self.draws,
            &mut self.patch,
            &self.source,
        ) || !self.patch.reserve(p)
        {
            return Err(Stale);
        }
        if !stamp.current() || !self.patch.materials.current() || !self.offers.iter().all(|o| o.current(pin)) {
            {
                why::<()>("advance", line!());
                return Err(Stale);
            }
        }
        let Ok(mut built) = BUILT.try_lock() else {
            {
                why::<()>("advance_wait", line!());
                return Ok(false);
            }
        };
        if built.0 != p.level || !pin.epoch.live() {
            {
                why::<()>("advance", line!());
                return Err(Stale);
            }
        }
        let layout = p.jobs.layout.as_mut().ok_or(Stale)?;
        let t = Instant::now();
        let admitted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            plan64::admit(g, &mut self.batch, layout, frame, pack_cost)
        }))
        .map_err(|_| {
            pin.epoch.cancel();
            Stale
        })??;
        if !admitted {
            {
                why::<()>("advance_wait", line!());
                return Ok(false);
            }
        }
        self.patch.exchange(p, &mut built.1);
        p.tex.publish();
        drop(built);
        stats::installed(self.offers.len());
        p.jobs.installed = Some(self.installed.clone());
        for (k, chain) in self.patch.materials.register.drain(..) {
            rac_engine::viewer::gpu::register_runtime_chain(k, chain);
        }
        if !self.patch.rebuilt.is_empty() {
            rac_engine::gsfull::texreq::set_in_use(pin.classes.iter().flat_map(|c| c.tex0.iter().copied()));
        }
        let elapsed = t.elapsed();
        if elapsed < plan64::FRAME_TIME {
            p.jobs.worst_swap = p.jobs.worst_swap.max(elapsed);
        }
        rac_engine::viewer::profile::span_add("body_age", self.since.elapsed().as_secs_f32() * 1000.);
        Ok(true)
    }
}
