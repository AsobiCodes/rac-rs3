//! [b13 P] Find-out timing of the overlay GS stage (RAC_GSTIME=N: one stderr line every N fields; off = nothing is counted).
//! Per stage the wall time of the `gsfull-gs` thread (ovl_pipe.rs), the raster back end's own times (gs_queue.rs RasterStats), and
//! the draws that cover the most pixels (bounding-box area per draw class, gs_queue.rs `Queue::push`).
use super::gs_raster::Ctx;
use super::gs_queue::RasterStats;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// Fields per report line (0 = off).
pub fn every() -> u64 {
    static V: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("RAC_GSTIME").ok().and_then(|v| v.parse().ok()).unwrap_or(0))
}

#[inline(always)]
pub fn on() -> bool {
    every() != 0
}

/// Stage slots of `add`.
pub const RASTER: usize = 0;
pub const SERVE: usize = 1;
pub const PRESENT: usize = 2;
pub const DIM: usize = 3;
pub const BOOST: usize = 4;
pub const FRONT: usize = 5;
pub const RECV: usize = 6;
pub const VU1_SEND: usize = 7;
pub const VU1_RECV: usize = 8;
pub const HD: usize = 9;
/// [b13 P2] The front layer's clears at a new field (`front_reset`; inside `raster`).
pub const CLEAR: usize = 10;
/// From the field's arrival to its first command, and from its finished picture to the next wait (hand-over, old picture dropped).
pub const BEFORE: usize = 11;
pub const AFTER: usize = 12;
const NAMES: [&str; 13] = ["raster", "serve", "present", "dim", "boost", "front", "gs_recv", "vu1_send", "vu1_recv", "hd", "clear", "before", "after"];
static NS: [AtomicU64; 13] = [const { AtomicU64::new(0) }; 13];

pub fn add(slot: usize, ns: u64) {
    NS[slot].fetch_add(ns, Ordering::Relaxed);
}

/// Draw class: ALPHA, TEST, prim type, overlay flags, frame base.
type Key = (u64, u64, u8, u8, u32);
static AREA: Mutex<Option<HashMap<Key, (u64, u64)>>> = Mutex::new(None);

/// A prim queued for the raster with pixel bounding box `bb` (x0, y0, x1, y1 inclusive).
pub fn note_prim(cx: &Ctx, ty: u8, bb: [i16; 4]) {
    let a = ((bb[2] as i64 - bb[0] as i64 + 1).max(0) * (bb[3] as i64 - bb[1] as i64 + 1).max(0)) as u64;
    let fl = cx.ovl as u8 | (cx.ozfx as u8) << 1 | (cx.ocover as u8) << 2 | ((cx.ofr != 0) as u8) << 3 | (cx.tme as u8) << 4 | (cx.zte as u8) << 5;
    let k = (cx.alpha, cx.test & 0xf_ffff, ty, fl, cx.fbp);
    let mut g = AREA.lock().unwrap();
    let e = g.get_or_insert_with(HashMap::new).entry(k).or_default();
    e.0 += a;
    e.1 += 1;
}

struct Last {
    stats: RasterStats,
    field: u64,
    at: std::time::Instant,
}
static LAST: Mutex<Option<Last>> = Mutex::new(None);

/// End of a field on the GS thread: every `every()` fields one line of mean ms per field and the top draw classes.
pub fn field_end(field: u64, s: &RasterStats) {
    let n = every();
    if n == 0 || field % n != 0 {
        return;
    }
    let mut l = LAST.lock().unwrap();
    let Some(p) = l.as_ref() else {
        *l = Some(Last { stats: s.clone(), field, at: std::time::Instant::now() });
        NS.iter().for_each(|a| a.store(0, Ordering::Relaxed));
        AREA.lock().unwrap().take();
        return;
    };
    let nf = (field - p.field).max(1) as f64;
    let ms = |v: u64| v as f64 / 1e6 / nf;
    let mut line = format!("GSTIME f{field} n{nf} wall {:.2}", p.at.elapsed().as_secs_f64() * 1e3 / nf);
    for (i, a) in NS.iter().enumerate() {
        line += &format!(" {} {:.2}", NAMES[i], ms(a.swap(0, Ordering::Relaxed)));
    }
    let q = &p.stats;
    line += &format!(
        " | par {:.2} ser {:.2} pre {:.2} cover {:.0}k zfail {:.0}k wr {:.0}k batches {:.0} prims {:.0} serial {:.0}",
        ms(s.par_ns - q.par_ns),
        ms(s.serial_ns - q.serial_ns),
        ms(s.pre_ns - q.pre_ns),
        (s.px.cover - q.px.cover) as f64 / nf / 1e3,
        (s.px.zfail - q.px.zfail) as f64 / nf / 1e3,
        (s.px.written - q.px.written) as f64 / nf / 1e3,
        (s.batches - q.batches) as f64 / nf,
        (s.batched_prims - q.batched_prims) as f64 / nf,
        (s.serial_prims - q.serial_prims) as f64 / nf,
    );
    eprintln!("{line}");
    if let Some(m) = AREA.lock().unwrap().take() {
        let mut v: Vec<_> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.0.cmp(&a.1.0));
        for (k, (a, c)) in v.iter().take(8) {
            eprintln!(
                "GSTIME   area {:.0}k n {:.0} alpha {:#x} test {:#x} ty {} fl {:#x} fbp {:#x}",
                *a as f64 / nf / 1e3,
                *c as f64 / nf,
                k.0,
                k.1,
                k.2,
                k.3,
                k.4
            );
        }
    }
    *l = Some(Last { stats: s.clone(), field, at: std::time::Instant::now() });
}

/// RAC_GSTIME_HASH=1 (with RAC_GSTIME): one line per overlay field with an FNV-1a hash of everything the field hands the window
/// (picture, depth, boost, front layer): the proof that a raster change leaves the output exact.
pub fn frame_hash(field: u64, parts: &[&[u8]]) {
    static H: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*H.get_or_init(|| std::env::var("RAC_GSTIME_HASH").is_ok_and(|v| v != "0")) {
        return;
    }
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for p in parts {
        for &b in p.iter() {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        h = (h ^ 0xff).wrapping_mul(0x100_0000_01b3);
    }
    eprintln!("GSHASH f{field} {h:016x}");
}
