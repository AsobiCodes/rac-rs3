//! VU1 observation switches (child module of `vu1aot`).
//!
//! `VU1DUMP=DIR`: every distinct micro memory image a run starts on is written once as `DIR\img_<fnv64>.bin` (16 KB),
//! and `DIR\prof.txt` collects, once each, `img <fnv64> entry <pc>` and `img <fnv64> jr <site> <target>` (hex; site = the
//! JR / JALR pair) for the generator (`tools/vu1aot/vu1gen.py --image`); `DIR\counts.txt` is rewritten every 5 s with runs
//! and pairs per image. JR targets are seen only on the interpreter (use with `VU1AOT=0` for a full list).
//! `VU1AOT_STATS=1` (or `VU1AOT=diff`): every 5 s one stderr line with the native / bail / interpreter counts, the bail
//! points and new diff-mode differences.
use crate::gsfull::vu1::Vu1;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static ON: AtomicBool = AtomicBool::new(false);

struct State {
    dir: Option<PathBuf>,
    stats: bool,
    mgen: u64,
    cur: u64,
    seen: HashSet<u64>,
    lines: HashSet<String>,
    counts: HashMap<u64, (u64, u64)>,
    pairs0: u64,
    last: Instant,
    logged: usize,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        let dir = std::env::var("VU1DUMP").ok().filter(|s| !s.is_empty()).map(PathBuf::from);
        if let Some(d) = &dir {
            let _ = std::fs::create_dir_all(d);
        }
        let stats = std::env::var("VU1AOT_STATS").is_ok_and(|v| v == "1") || std::env::var("VU1AOT").is_ok_and(|v| v == "diff");
        ON.store(dir.is_some() || stats, Ordering::Relaxed);
        Mutex::new(State {
            dir,
            stats,
            mgen: 0,
            cur: 0,
            seen: HashSet::new(),
            lines: HashSet::new(),
            counts: HashMap::new(),
            pairs0: 0,
            last: Instant::now(),
            logged: 0,
        })
    })
}

/// True when a switch is set (checked once).
#[inline]
pub(crate) fn on() -> bool {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let _ = state();
    });
    ON.load(Ordering::Relaxed)
}

fn fnv(m: &[u64]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for w in m {
        h ^= *w;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

impl State {
    fn line(&mut self, l: String) {
        let Some(d) = &self.dir else { return };
        if self.lines.insert(l.clone()) {
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(d.join("prof.txt")) {
                let _ = writeln!(f, "{l}");
            }
        }
    }
}

/// Before a run: image change, entry.
pub(crate) fn run_start(vu: &Vu1, start: usize) {
    let mut s = state().lock().unwrap();
    s.pairs0 = vu.st.pairs;
    if s.dir.is_none() {
        return;
    }
    if s.mgen != vu.micro_gen() {
        s.mgen = vu.micro_gen();
        let cur = fnv(vu.micro());
        s.cur = cur;
        if s.seen.insert(cur) {
            let p = s.dir.as_ref().unwrap().join(format!("img_{:016x}.bin", s.cur));
            let b: Vec<u8> = vu.micro().iter().flat_map(|w| w.to_le_bytes()).collect();
            let _ = std::fs::write(p, b);
        }
    }
    let l = format!("img {:016x} entry {:x}", s.cur, start & 0x3ff8);
    s.line(l);
}

/// A JR / JALR at `site` went to `target` (interpreter).
pub(crate) fn jr(site: usize, target: usize) {
    let mut s = state().lock().unwrap();
    if s.dir.is_some() {
        let l = format!("img {:016x} jr {:x} {:x}", s.cur, site, target);
        s.line(l);
    }
}

/// After a run: counts, the periodic files and stderr line.
pub(crate) fn run_end(vu: &mut Vu1) {
    let mut s = state().lock().unwrap();
    let dp = vu.st.pairs - s.pairs0;
    let cur = s.cur;
    let c = s.counts.entry(cur).or_default();
    c.0 += 1;
    c.1 += dp;
    if s.last.elapsed().as_secs() < 5 {
        return;
    }
    s.last = Instant::now();
    if let Some(d) = &s.dir {
        let mut v: Vec<_> = s.counts.iter().collect();
        v.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
        let txt: String = v.iter().map(|(h, (r, p))| format!("img {h:016x} runs {r} pairs {p}\n")).collect();
        let _ = std::fs::write(d.join("counts.txt"), txt);
    }
    if s.stats {
        let a = &vu.aot;
        let mut top: Vec<_> = a.bail_at.iter().collect();
        top.sort_by(|x, y| y.1.cmp(x.1));
        top.truncate(8);
        eprintln!(
            "vu1aot: mode {:?} runs {} pairs {} native {} bails {} interp {} compared {} differed {} bail_at {:?}",
            vu.aot_mode, vu.st.runs, vu.st.pairs, a.native, a.bails, a.interp, a.compared, a.differed, top
        );
        for l in &vu.diff_log[s.logged.min(vu.diff_log.len())..] {
            eprintln!("{l}");
        }
        s.logged = vu.diff_log.len();
    }
}
