//! Optional run counters. Formatting and clock reads stay behind the switch.
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};
use std::time::Duration;

static ON: AtomicBool = AtomicBool::new(false);
static TOTAL: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
pub type Site = (&'static str, u32);
static HITS: Mutex<BTreeMap<Site, u64>> = Mutex::new(BTreeMap::new());
static REFUSED: Mutex<BTreeMap<Site, u64>> = Mutex::new(BTreeMap::new());
thread_local! {
    static UNIT:Cell<u32>=const{Cell::new(0)};
    static LAST:Cell<Site>=const{Cell::new(("unknown",0))};
}

pub struct Run(bool);

pub fn begin() -> Run {
    let on = super::enabled() && crate::devtune::f32("body_why", 0.) > 0.5;
    if on {
        for n in &TOTAL {
            n.store(0, Relaxed);
        }
        HITS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        REFUSED.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    ON.store(on, Relaxed);
    Run(on)
}

impl Drop for Run {
    fn drop(&mut self) {
        if !self.0 || !ON.swap(false, Relaxed) {
            return;
        }
        let [offered, prepared, installed, late, ns] = TOTAL.each_ref().map(|n| n.load(Relaxed));
        let reasons = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
        let by = reasons
            .iter()
            .map(|((name, line), n)| format!("{name}:{line}={n}"))
            .collect::<Vec<_>>()
            .join(",");
        eprintln!(
            "body_why offered={offered} prepared={prepared} installed={installed} late={late} refused={} reasons=[{by}] worst_window_ms={:.3}",
            reasons.values().sum::<u64>(),
            ns as f64 / 1e6
        );
    }
}

#[inline]
pub fn on() -> bool {
    ON.load(Relaxed)
}
#[inline]
pub fn unit(id: u32) {
    if on() {
        UNIT.set(id);
    }
}
pub fn offered() {
    count(0, 1)
}
pub fn prepared(n: usize) {
    count(1, n)
}
pub fn installed(n: usize) {
    count(2, n)
}
pub fn late() {
    count(3, 1)
}
fn count(index: usize, n: usize) {
    if on() {
        TOTAL[index].fetch_add(n as u64, Relaxed);
    }
}
pub fn window(elapsed: Duration) {
    if on() {
        TOTAL[4].fetch_max(elapsed.as_nanos() as u64, Relaxed);
    }
}

#[inline]
pub fn note(name: &'static str, line: u32) {
    if !on() {
        return;
    }
    let site = (name, line);
    LAST.set(site);
    let n = {
        let Ok(mut hits) = HITS.try_lock() else { return };
        let n = hits.entry(site).or_default();
        *n += 1;
        *n
    };
    if n.is_power_of_two() {
        eprintln!(
            "body_why {name}:{line} class={:#x} n={n} host={} device={}",
            UNIT.get(),
            super::HOST.used(),
            super::DEVICE.used()
        );
    }
}

pub fn last() -> Site {
    if on() { LAST.get() } else { ("off", 0) }
}
pub fn refused() {
    refused_at(last());
}
pub fn refused_at(reason: Site) {
    if on() {
        let Ok(mut totals) = REFUSED.try_lock() else {
            return;
        };
        *totals.entry(reason).or_default() += 1;
    }
}

#[track_caller]
pub fn none<T>(name: &'static str) -> Option<T> {
    if on() {
        note(name, std::panic::Location::caller().line());
    }
    None
}

#[track_caller]
pub fn stale(name: &'static str) -> super::Stale {
    if on() {
        note(name, std::panic::Location::caller().line());
    }
    super::Stale
}
