//! A single lease may be in the builder or on the window, never both.
use super::super::{Epoch, Offer, Priority, enabled};
use super::{Picture, Ready, Work, pack, stats};
use crate::scene_draw::Props;
use rac_engine::viewer::Gpu;
use rac_engine::viewer::gpu::plan64::{self, HOST, Layout, Redraw};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

const CAP: usize = 64;
const GROUP: usize = 8;
const POLL: Duration = Duration::from_millis(5);

#[derive(Clone)]
struct Pending {
    single: bool,
    src: Arc<Offer>,
    since: Instant,
}

type Inbox = [Option<Pending>; CAP];
const EMPTY: Inbox = [const { None }; CAP];

type Revision = (u32, u32, u32);
fn revision(c: &crate::scene::RamClass) -> Revision {
    (c.hdr, c.model, c.rev)
}

#[derive(Default)]
struct Refusals {
    epoch: Option<Epoch>,
    keys: std::collections::BTreeSet<Revision>,
    waiting: std::collections::BTreeMap<Revision, Weak<rac_engine::texpack::hudrepl::Slot>>,
}

impl Refusals {
    fn has(&self, epoch: &Epoch, c: &crate::scene::RamClass) -> bool {
        self.epoch.as_ref().is_some_and(|e| e.same(epoch))
            && (self.keys.contains(&revision(c))
                || self
                    .waiting
                    .get(&revision(c))
                    .and_then(Weak::upgrade)
                    .is_some_and(|s| s.state() == rac_engine::texpack::hudrepl::State::Pending))
    }
    fn remember(&mut self, o: &Offer) {
        if !self.epoch.as_ref().is_some_and(|e| e.same(&o.epoch)) {
            self.keys.clear();
            self.waiting.clear();
            self.epoch = Some(o.epoch.clone());
        }
        if let Some(page) = super::materials::pending() {
            self.waiting.insert(revision(&o.class), Arc::downgrade(&page));
        } else {
            self.keys.insert(revision(&o.class));
        }
    }
}

struct Hub {
    refused: Refusals,
    thread: Option<Thread>,
    starting: bool,
    epoch: Option<Epoch>,
    inbox: Inbox,
    removed: Inbox,
    active: [Option<Arc<Offer>>; GROUP],
    work: Option<Box<Work>>,
    revoke: bool,
    delivery: Option<Delivery>,
}

static HUB: Mutex<Hub> = Mutex::new(Hub {
    refused: Refusals {
        epoch: None,
        keys: std::collections::BTreeSet::new(),
        waiting: std::collections::BTreeMap::new(),
    },
    thread: None,
    starting: false,
    epoch: None,
    inbox: EMPTY,
    removed: EMPTY,
    revoke: false,
    active: [const { None }; GROUP],
    work: None,
    delivery: None,
});

fn locked() -> std::sync::MutexGuard<'static, Hub> {
    HUB.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn same_model(x: &Offer, y: &Offer) -> bool {
    let (a, b) = (&x.class, &y.class);
    x.epoch.same(&y.epoch)
        && (a.hdr, a.rev, a.model, a.file) == (b.hdr, b.rev, b.model, b.file)
        && Arc::ptr_eq(&a.class, &b.class)
        && a.tex0 == b.tex0
        && a.words == b.words
        && match (&a.level_tex, &b.level_tex) {
            (Some(l), Some(r)) => Arc::ptr_eq(l, r),
            (None, None) => true,
            _ => false,
        }
        && x.images.len() == y.images.len()
        && x.images.iter().zip(&y.images).all(|(a, b)| a.same(b))
}

fn same(a: &Offer, b: &Offer) -> bool {
    a.priority == b.priority
        && (Arc::ptr_eq(&a.class, &b.class) || a.class.file && a.class.level_tex.is_some())
        && a.instances == b.instances
        && same_model(a, b)
}

fn destination(queue: &Inbox, src: &Offer) -> Option<usize> {
    let mut free = None;
    let mut speculative = None;
    for (i, p) in queue.iter().enumerate() {
        let Some(p) = p else {
            free = Some(i);
            continue;
        };
        let old = &p.src;
        if old.epoch.same(&src.epoch) && old.class.hdr == src.class.hdr {
            return (src.priority >= old.priority || src.priority != Priority::Ahead).then_some(i);
        }
        if old.priority == Priority::Ahead && src.priority > old.priority {
            speculative = Some(i);
        }
    }
    free.or(speculative)
}

// Only the producer and builder wait for this metadata. The window always polls.
pub(super) fn refused(epoch: &Epoch, c: &crate::scene::RamClass) -> bool {
    locked().refused.has(epoch, c)
}

pub(super) fn push(src: Offer) -> bool {
    stats::unit(src.class.hdr);
    if src.priority == Priority::Ahead && super::pressure() {
        return super::why::<()>("ahead_pressure", line!()).is_some();
    }
    if src.images.iter().any(|i| !super::materials::ready(i)) {
        return super::why::<()>("await_image", line!()).is_some();
    }
    if src.instances.is_empty() != (src.priority == Priority::Ahead) {
        return super::why::<()>("offer_records", line!()).is_some();
    }
    let epoch = src.epoch.clone();
    let mut hub = locked();
    if hub.refused.has(&epoch, &src.class) {
        return true;
    }
    if !epoch.live() {
        return super::why::<()>("push", line!()).is_some();
    }
    if hub.active.iter().flatten().any(|o| same(o, &src)) {
        return true;
    }
    let Some(at) = destination(&hub.inbox, &src) else {
        return super::why::<()>("push", line!()).is_some();
    };
    if let Some(old) = &hub.inbox[at]
        && same(&old.src, &src)
    {
        return true;
    }
    let start = hub.thread.is_none() && !hub.starting;
    let memory = if start {
        let Some(m) = HOST.reserve((2 << 20) + (256 << 10)) else {
            return super::why::<()>("push", line!()).is_some();
        };
        hub.starting = true;
        Some(m)
    } else {
        None
    };
    hub.epoch = Some(epoch.clone());
    let single = hub.inbox[at]
        .as_ref()
        .is_some_and(|p| p.single && revision(&p.src.class) == revision(&src.class));
    let old = hub.inbox[at].replace(Pending {
        single,
        src: Arc::new(src),
        since: Instant::now(),
    });
    if let Some(t) = &hub.thread {
        t.unpark();
    }
    drop(hub);
    drop(old);

    if let Some(memory) = memory {
        let spawned = thread::Builder::new()
            .name("body-builder".into())
            .stack_size(2 << 20)
            .spawn(move || {
                let _memory = memory;
                run();
            });
        if spawned.is_err() {
            epoch.cancel();
            let mut h = locked();
            h.starting = false;
            drop(h);
            purge();
            return super::why::<()>("push", line!()).is_some();
        }
    }
    true
}

pub(super) fn discard(epoch: &Epoch) {
    if let Ok(mut h) = HUB.try_lock() {
        for i in 0..CAP {
            if h.inbox[i].as_ref().is_some_and(|q| q.src.epoch.same(epoch)) && h.removed[i].is_none() {
                h.removed[i] = h.inbox[i].take();
            }
        }
        if h.work.as_ref().is_some_and(|w| w.base.epoch.same(epoch)) {
            h.revoke = true;
        }
        if let Some(t) = &h.thread {
            t.unpark();
        }
    }
}

fn purge() {
    let mut removed = EMPTY;
    let shed = super::pressure();
    let off = !enabled();
    let mut h = locked();
    let trash = std::mem::replace(&mut h.removed, EMPTY);
    if off {
        h.revoke = h.work.is_some();
        h.epoch = None;
    }
    for (out, entry) in removed.iter_mut().zip(&mut h.inbox) {
        if off
            || entry
                .as_ref()
                .is_some_and(|p| !p.src.epoch.live() || shed && p.src.priority == Priority::Ahead)
        {
            *out = entry.take();
        }
    }
    drop(h);
    drop(trash);
}

fn needed(p: &Props, o: &Offer) -> bool {
    let unit = o.class.hdr;
    if unit == crate::wx2_menu::MENU_CLASS
        || p.waiting.iter().any(|(c, _)| c.hdr == unit)
        || p.late.iter().any(|c| c.hdr == unit)
        || p.page_wait.iter().any(|w| w.0 == crate::studio::alias(unit))
        || p.gear_wait.iter().any(|w| {
            w.0 == unit
                && w.1
                    .iter()
                    .any(|(k, _)| p.plain.open(*k) || p.file_wait.contains(k))
        })
    {
        return false;
    }
    if o.images.iter().any(|i| {
        p.ram_tex
            .get(&i.word)
            .is_some_and(|&(_, v)| i.base.as_ref().map(|b| b.1) != Some(v))
    }) {
        return false;
    }
    if !pack::resident(p, o) {
        return true;
    }
    needs_slots(
        o,
        &p.cast,
        &p.jobs.low,
        &p.by_class,
        p.wardrobe.look(),
        &p.decoded,
    )
}

pub(super) fn needs_slots(
    o: &Offer,
    cast: &rac_engine::viewer::studio::Casting,
    low: &std::collections::HashSet<(u32, u32)>,
    by_class: &std::collections::HashMap<u32, Vec<usize>>,
    look: Option<u32>,
    decoded: &std::collections::HashMap<u32, Arc<super::MobyClass>>,
) -> bool {
    let unit = o.class.hdr;
    let alt = crate::studio::alias(unit);
    let detailed = cast.has(alt) && !cast.pending(alt);
    let n = o
        .instances
        .iter()
        .filter(|i| detailed && i.alpha >= 64 && !i.additive && !low.contains(&(unit, i.record)))
        .count();
    let have = |id| by_class.get(&id).map_or(0, Vec::len);
    n > have(alt)
        || o.instances.len() - n > have(unit)
        || (n > 0
            && rac_engine::viewer::studio::visor::on()
            && look != Some(4)
            && crate::visor::key(alt).is_some_and(|k| decoded.contains_key(&k) && n > have(k)))
}

fn pick(items: &Inbox, p: &Props, base: &Layout) -> Vec<Arc<Offer>> {
    let mut candidates = items
        .iter()
        .flatten()
        .filter(|q| {
            let o = &q.src;
            base.epoch.same(&o.epoch) && needed(p, o) && o.images.iter().all(|i| i.base.is_some())
        })
        .collect::<Vec<_>>();
    candidates.sort_by_key(|q| (std::cmp::Reverse(q.src.priority), q.since));
    let Some(first) = candidates.first() else {
        return Vec::new();
    };
    if first.single || first.src.priority == Priority::Ahead {
        return vec![first.src.clone()];
    }
    let field = first.src.field;
    let mut out: Vec<_> = candidates
        .into_iter()
        .filter(|q| !q.single && q.src.priority != Priority::Ahead && q.src.field == field)
        .take(GROUP)
        .collect();
    out.sort_by_key(|q| (crate::moby_parts::split(q.src.class.hdr).1.is_some(), q.since));
    out.into_iter().map(|q| q.src.clone()).collect()
}

pub(super) fn invalidate(base: &Layout) {
    if let Ok(mut h) = HUB.try_lock()
        && h.work.as_ref().is_some_and(|w| w.base.epoch.same(&base.epoch))
    {
        h.revoke = true;
        if let Some(t) = &h.thread {
            t.unpark();
        }
    }
}

pub(super) fn preparing(epoch: &Epoch, class: &Arc<crate::scene::RamClass>) -> bool {
    HUB.try_lock().is_ok_and(|h| {
        h.active
            .iter()
            .flatten()
            .any(|o| o.epoch.same(epoch) && o.priority != Priority::Ahead && Arc::ptr_eq(class, &o.class))
    })
}

fn select(h: &mut Hub, work: &Work) {
    for (i, o) in work.offers.iter().enumerate() {
        if o.priority != Priority::Ahead {
            stats::offered();
        }
        h.active[i] = Some(o.clone());
        if let Some(p) = h
            .inbox
            .iter_mut()
            .find(|p| p.as_ref().is_some_and(|q| Arc::ptr_eq(&q.src, o)))
        {
            *p = None;
        }
    }
}

// An idle lease can start new classes, replacements and extra instances between redraws.
fn next(h: &mut Hub) -> Option<Box<Work>> {
    let work = h.work.as_ref()?;
    if !work.lease.open() {
        h.revoke = true;
    }
    if h.revoke || !work.offers.is_empty() {
        return h.work.take();
    }
    let first = h
        .inbox
        .iter()
        .flatten()
        .filter(|q| q.src.epoch.same(&work.base.epoch) && work.seed.accepts(&q.src))
        .min_by_key(|q| (std::cmp::Reverse(q.src.priority), q.since))?;
    let mut group: Vec<_> = h
        .inbox
        .iter()
        .flatten()
        .filter(|q| {
            (!q.single || std::ptr::eq(*q, first))
                && q.src.epoch.same(&work.base.epoch)
                && q.src.field == first.src.field
                && (q.src.priority == Priority::Ahead) == (first.src.priority == Priority::Ahead)
                && work.seed.accepts(&q.src)
        })
        .collect();
    group.sort_by_key(|q| (std::cmp::Reverse(q.src.priority), q.since));
    let count = if first.single || first.src.priority == Priority::Ahead {
        1
    } else {
        GROUP
    };
    group.truncate(count);
    group.sort_by_key(|q| (crate::moby_parts::split(q.src.class.hdr).1.is_some(), q.since));
    let mut work = h.work.take()?;
    work.since = first.since;
    work.offers = group.into_iter().map(|q| q.src.clone()).collect();
    select(h, &work);
    Some(work)
}

fn failed_capture(offers: &[Arc<Offer>]) {
    let Ok(mut h) = HUB.try_lock() else { return };
    for o in offers {
        let Some(i) = h
            .inbox
            .iter()
            .position(|q| q.as_ref().is_some_and(|q| Arc::ptr_eq(&q.src, o)))
        else {
            continue;
        };
        if offers.len() > 1 {
            h.inbox[i].as_mut().unwrap().single = true;
            continue;
        }
        if h.removed[i].is_none() {
            if o.priority != Priority::Ahead {
                h.refused.remember(o);
                stats::offered();
                stats::refused();
            }
            h.removed[i] = h.inbox[i].take();
        }
    }
}

pub(super) fn start(g: &Gpu, p: &Props, base: &Layout, frame: &Redraw, cost: Duration) -> bool {
    if !frame.fits(cost) || !pack::stable(p) {
        return super::why::<()>("start", line!()).is_some();
    }
    let snapshot = {
        let Ok(h) = HUB.try_lock() else {
            return super::why::<()>("start", line!()).is_some();
        };
        if h.thread.is_none() || h.active[0].is_some() {
            return super::why::<()>("start", line!()).is_some();
        }
        h.inbox.clone()
    };
    let offers = pick(&snapshot, p, base);
    stats::unit(offers.first().map_or(0, |o| o.class.hdr));
    let surplus: [bool; CAP] = std::array::from_fn(|i| {
        snapshot[i]
            .as_ref()
            .is_some_and(|q| base.epoch.same(&q.src.epoch) && !needed(p, &q.src))
    });
    {
        let Ok(mut h) = HUB.try_lock() else {
            return super::why::<()>("start", line!()).is_some();
        };
        for (i, entry) in snapshot.iter().enumerate() {
            if let Some(q) = entry
                && surplus[i]
                && h.removed[i].is_none()
                && h.inbox[i].as_ref().is_some_and(|x| Arc::ptr_eq(&x.src, &q.src))
            {
                h.removed[i] = h.inbox[i].take();
            }
        }
        if let Some(w) = &h.work {
            if !w.lease.open() || !base.accepts(&w.base) || offers.first().is_some_and(|o| !w.seed.accepts(o)) {
                h.revoke = true;
            }
            if let Some(t) = &h.thread {
                t.unpark();
            }
            return super::why::<()>("start", line!()).is_some();
        }
        if h.active[0].is_some() {
            return super::why::<()>("start", line!()).is_some();
        }
    }
    let since = snapshot
        .iter()
        .flatten()
        .find(|q| offers.first().is_some_and(|o| Arc::ptr_eq(o, &q.src)))
        .map_or_else(Instant::now, |q| q.since);
    if !frame.fits(Duration::from_micros(40)) {
        return super::why::<()>("start", line!()).is_some();
    }
    let Some(seed) = pack::Seed::capture(p) else {
        failed_capture(&offers);
        return false;
    };
    if !frame.fits(Duration::from_micros(40)) {
        return super::why::<()>("lease_budget", line!()).is_some();
    }
    let Some(lease) = plan64::lease(g, base) else {
        if !plan64::body_install::lease_busy() && base.epoch.live() {
            failed_capture(&offers);
        }
        return false;
    };
    let work = Box::new(Work {
        base: base.clone(),
        lease,
        offers,
        seed,
        since,
    });
    let Ok(mut h) = HUB.try_lock() else {
        return super::why::<()>("start", line!()).is_some();
    };
    if h.active[0].is_some() || h.work.is_some() || !base.epoch.live() || h.thread.is_none() {
        return super::why::<()>("start", line!()).is_some();
    }
    select(&mut h, &work);
    h.revoke = false;
    h.work = Some(work);
    if let Some(t) = &h.thread {
        t.unpark();
    }
    true
}

// The return slot has one writer. Mutex makes it shareable for Send-only GPU handles.
type Return = Arc<OnceLock<Mutex<Box<Ready>>>>;
pub(super) struct Delivery {
    pub item: Option<Box<Ready>>,
    back: Return,
    worker: Thread,
}

impl Drop for Delivery {
    fn drop(&mut self) {
        if let Some(item) = self.item.take() {
            let _ = self.back.set(Mutex::new(item));
            self.worker.unpark();
        }
    }
}

pub(super) fn poll() -> Option<Delivery> {
    HUB.try_lock().ok()?.delivery.take()
}

fn retained(in_flight: bool, pin: &Weak<Picture>) -> bool {
    in_flight || pin.strong_count() != 0
}

fn handoff(mut item: Box<Ready>, retired: &mut Vec<Box<Ready>>) -> Box<Ready> {
    let epoch = item.source.base.epoch.clone();
    let worker = thread::current();
    let mut back: Return = Arc::new(OnceLock::new());
    let start = Instant::now();
    drop(Delivery {
        item: Some(item),
        back: back.clone(),
        worker: worker.clone(),
    });
    item = returned(&mut back).expect("private return");
    item.patch.cost = item.patch.cost.saturating_add(start.elapsed());
    loop {
        if item.retire {
            return item;
        }
        if !epoch.live() || !enabled() {
            item.pin = Weak::new();
            return item;
        }
        if !matches!(epoch.attempt(|| item.batch.refill()), Ok(Ok(()))) {
            item.pin = Weak::new();
            if epoch.live() {
                if item.offers.len() > 1 {
                    split(&item.offers)
                } else {
                    reject(&item.offers[0]);
                }
            }
            return item;
        }
        locked().delivery = Some(Delivery {
            item: Some(item),
            back: back.clone(),
            worker: worker.clone(),
        });
        item = loop {
            if let Some(done) = returned(&mut back) {
                break done;
            }
            if (!epoch.live() || !enabled())
                && let Some(mut out) = locked().delivery.take()
                && let Some(stale) = out.item.take()
            {
                break stale;
            }
            purge();
            retired.retain(|r| retained(r.batch.in_flight(), &r.pin));
            thread::park_timeout(POLL);
        };
    }
}

fn returned(back: &mut Return) -> Option<Box<Ready>> {
    Some(
        Arc::get_mut(back)?
            .take()?
            .into_inner()
            .unwrap_or_else(|e| e.into_inner()),
    )
}

fn retry(offers: &[Arc<Offer>], single: bool) {
    if !enabled() {
        return;
    }
    let mut h = locked();
    for o in offers {
        if !o.epoch.live() || h.inbox.iter().flatten().any(|p| p.src.class.hdr == o.class.hdr) {
            continue;
        }
        if let Some(i) = destination(&h.inbox, o) {
            h.inbox[i] = Some(Pending {
                single,
                src: o.clone(),
                since: Instant::now(),
            });
        }
    }
}

fn split(offers: &[Arc<Offer>]) {
    retry(offers, true);
    let mut h = locked();
    for q in h.inbox.iter_mut().flatten() {
        if offers
            .iter()
            .any(|o| o.epoch.same(&q.src.epoch) && revision(&o.class) == revision(&q.src.class))
        {
            q.single = true;
        }
    }
}

fn reject(o: &Offer) {
    stats::refused();
    remember(o);
}

fn remember(o: &Offer) {
    let mut h = locked();
    if !o.epoch.live() {
        return;
    }
    h.refused.remember(o);
    let old = h
        .inbox
        .iter_mut()
        .find(|q| {
            q.as_ref()
                .is_some_and(|q| q.src.epoch.same(&o.epoch) && revision(&q.src.class) == revision(&o.class))
        })
        .and_then(Option::take);
    drop(h);
    drop(old);
}

type Warming = (Weak<rac_engine::texpack::hudrepl::Slot>, Arc<Offer>);

fn resume_pages(pages: &mut Vec<Warming>) {
    pages.retain(|(page, o)| {
        if !o.epoch.live() || super::pressure() {
            return false;
        }
        if page
            .upgrade()
            .is_some_and(|s| s.state() == rac_engine::texpack::hudrepl::State::Pending)
        {
            return true;
        }
        retry(std::slice::from_ref(o), true);
        false
    });
}

fn run() {
    rac_engine::hot::idle();
    {
        let mut h = locked();
        h.thread = Some(thread::current());
        h.starting = false;
    }
    let mut warm = Vec::new();
    let mut pages = Vec::new();
    let mut retired: Vec<Box<Ready>> = Vec::new();
    loop {
        purge();
        retired.retain(|r| retained(r.batch.in_flight(), &r.pin));
        super::trim(&mut warm);
        resume_pages(&mut pages);
        let (work, revoked) = {
            let mut h = locked();
            if h.work.is_none() && retired.is_empty() && h.epoch.as_ref().is_none_or(|e| !e.live()) {
                h.thread = None;
                h.epoch = None;
                return;
            }
            if retired.len() < 4 || h.revoke {
                let job = next(&mut h);
                (job, std::mem::take(&mut h.revoke))
            } else {
                (None, false)
            }
        };
        let Some(work) = work else {
            thread::park_timeout(POLL);
            continue;
        };
        let epoch = work.base.epoch.clone();
        let offers = work.offers.clone();
        drop(super::materials::pending());
        if revoked {
            if epoch.live() {
                retry(&offers, false);
            }
        } else if let Ok(result) = epoch.attempt(|| super::build(*work, &mut warm)) {
            if let Some(item) = result {
                let item = handoff(item, &mut retired);
                if let Some(reason) = item.failed
                    && epoch.live()
                {
                    if offers.len() > 1 {
                        split(&offers);
                    } else {
                        stats::refused_at(reason);
                        remember(&offers[0]);
                    }
                }
                retired.push(item);
            } else if epoch.live() && offers.len() > 1 {
                split(&offers);
            } else if let Some(o) = offers.first().filter(|o| {
                o.priority != Priority::Ahead && epoch.live() && o.images.iter().all(|i| i.current())
            }) {
                reject(o);
            } else if let Some(o) = offers
                .first()
                .filter(|o| o.priority == Priority::Ahead && epoch.live())
                && let Some(page) = super::materials::pending()
                && pages.len() < GROUP
            {
                pages.push((Arc::downgrade(&page), o.clone()));
            }
        }
        let old = std::mem::replace(&mut locked().active, [const { None }; GROUP]);
        drop(old);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::offered;
    use super::*;

    #[test]
    fn refusal_only_covers_one_load_and_revision() {
        let mut r = Refusals::default();
        let e = Epoch::new(1, 2, 3);
        let mut o = offered(&e, 22, Priority::Visible);
        r.remember(&o);
        assert!(r.has(&e, &o.class));
        assert!(!r.has(&Epoch::new(1, 2, 3), &o.class));
        Arc::get_mut(&mut o.class).unwrap().rev += 1;
        assert!(!r.has(&e, &o.class));
    }

    #[test]
    fn reload_waits_for_both_upload_and_picture_release() {
        let epoch = Epoch::new(1, 2, 3);
        let picture = Arc::new(Picture {
            epoch: epoch.clone(),
            packet: 7,
            wanted: 6,
            sample: 6,
            classes: Vec::new(),
            records: Arc::new(Vec::new()),
            residual: None,
            memory: HOST.reserve(512).unwrap(),
        });
        let pin = Arc::downgrade(&picture);
        epoch.cancel();
        assert!(retained(true, &pin));
        assert!(retained(false, &pin));
        drop(picture);
        assert!(retained(true, &pin));
        assert!(!retained(false, &pin));
    }

    #[test]
    fn full_queue_sheds_speculation_and_preserves_visible_copies() {
        let epoch = Epoch::new(1, 2, 3);
        let mut items: Inbox = std::array::from_fn(|i| {
            Some(Pending {
                single: false,
                src: Arc::new(offered(&epoch, i as u32 + 1, Priority::Visible)),
                since: Instant::now(),
            })
        });
        let ahead = offered(&epoch, 110, Priority::Ahead);
        let player = offered(&epoch, 111, Priority::PlayerOrWeapon);
        assert_eq!(destination(&items, &ahead), None);
        assert_eq!(destination(&items, &player), None);
        items[4] = Some(Pending {
            single: false,
            src: Arc::new(ahead),
            since: Instant::now(),
        });
        assert_eq!(destination(&items, &player), Some(4));
        items[4] = Some(Pending {
            single: false,
            src: Arc::new(player),
            since: Instant::now(),
        });
        let group = pick(&items, &Props::default(), &Layout::new(epoch));
        assert_eq!(group.len(), GROUP);
        assert!(group.iter().any(|o| o.class.hdr == 111));
    }

    #[test]
    fn isolated_failure_leaves_the_following_class_eligible() {
        let base = Layout::new(Epoch::new(1, 2, 3));
        let p = Props::default();
        let mut inbox = EMPTY;
        let mut refused = Refusals::default();
        for (i, u) in [9, 10].into_iter().enumerate() {
            inbox[i] = Some(Pending {
                src: Arc::new(offered(&base.epoch, u, Priority::Visible)),
                since: Instant::now(),
                single: true,
            });
        }
        let one = pick(&inbox, &p, &base);
        assert_eq!(one.len(), 1);
        refused.remember(&inbox[0].take().unwrap().src);
        let next = pick(&inbox, &p, &base);
        assert_eq!(next[0].class.hdr, 10);
        assert!(!refused.has(&base.epoch, &next[0].class));
    }

    #[test]
    fn demand_and_order_are_part_of_deduplication() {
        let epoch = Epoch::new(1, 2, 3);
        let a = offered(&epoch, 19, Priority::Visible);
        let mut b = offered(&epoch, 19, Priority::Visible);
        Arc::get_mut(&mut b.class).unwrap().class = a.class.class.clone();
        assert!(same_model(&a, &b));
        assert!(!same(&a, &b));
        b.class = a.class.clone();
        b.field += 1;
        assert!(same(&a, &b));
        b.instances.swap(0, 1);
        assert!(!same(&a, &b));
        b.instances.push(a.instances[0]);
        assert!(!same(&a, &b));
        let mut p = Props::default();
        p.taken.insert(19, 3);
        p.models.insert(19, 2);
        p.decoded.insert(19, a.class.class.clone());
        p.by_class.insert(19, vec![0, 1]);
        assert!(!needed(&p, &a));
        assert!(needed(&p, &b));
    }
}
