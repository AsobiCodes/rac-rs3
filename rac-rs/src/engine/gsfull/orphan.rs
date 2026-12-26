//! Orphan moby runs in HUD overlay mode. The overlay skips the moby program (`overlay::MENU_PROG`) because the pack draws the
//! mobies natively from the game's moby table. The game also draws models that are NOT in that picture: R&C3's comm monitor shows a
//! character whose record sits 440 m away with its drawn byte clear, drawn by the level's own code with its own transform [C: level 20
//! dump d11_20, class 0x81cdf0, record 0x1d80a40; run ok1_20]. Such a run is told from the others by its strip indices: every moby
//! packet (near, far, metal) unpacks its own index list (VIF UNPACK V4-8) before its run, static data of the class. The pack hands
//! over the keys (`key`) of the index lists of the classes it draws natively (`set_native`), the VIF front end keeps the key of the
//! last index list unpacked into VU1 memory, and a moby run whose key is in no native class runs as an effect (depth-tested
//! overlay pixels, PS2 resolution). The texture does NOT tell them apart: the game uploads each moby's texture to one shared slot
//! just before its draw, so 34 classes of level 20 hold the same TEX0 word [C: dump d11_20, TEX0 0x80058385ddb08f00; run t14n_20].
//! Off until a pack calls `set_native` (R&C1 never, R&C2 not yet); RAC2_ORPHANS=0 = off, RAC2_ORPHANLOG=1 = each orphan key once.
//! The same switch carries the side-buffer rule (overlay.rs `side_target`): a moby run into a buffer narrower than the displayed one
//! always runs, whatever its class.

use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Generations kept: the GS pipe draws a field after the pack read the RAM of a later one, so a class that was native one or two
/// fields ago still is.
const GENS: usize = 3;

static ON: AtomicBool = AtomicBool::new(false);
static SETS: RwLock<[Vec<u64>; GENS]> = RwLock::new([Vec::new(), Vec::new(), Vec::new()]);

fn allowed() -> bool {
    static A: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *A.get_or_init(|| std::env::var("RAC2_ORPHANS").map_or(true, |v| v.trim() != "0"))
}

/// The index-list keys (`key`) of every packet of every class the pack draws natively this field.
pub fn set_native(words: impl Iterator<Item = u64>) {
    let mut v: Vec<u64> = words.collect();
    v.sort_unstable();
    v.dedup();
    let Ok(mut s) = SETS.write() else { return };
    s.rotate_right(1);
    s[0] = v;
    ON.store(allowed(), Ordering::Relaxed);
    GEN.fetch_add(1, Ordering::Relaxed);
}

/// `set_native` calls so far (RAC2_ORPHANLOG=N with N >= 2 logs only from the N-th one on: the first fields of a level hold every
/// class as an orphan while the pack still builds them).
static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// No native mobies (a level change): every moby run is skipped again until the next `set_native`.
pub fn clear() {
    ON.store(false, Ordering::Relaxed);
    if let Ok(mut runs) = RUNS.write() {
        runs.clear();
    }
    if let Ok(mut s) = SETS.write() {
        s.iter_mut().for_each(Vec::clear);
    }
}

// Submission and the end marker execute on the same VU worker. A later
// scene snapshot can change SETS while this field is still in the queue.
// Keep the display-target runs separate from the diagnostic census.
thread_local! {
    static SUBMITTED: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}

type Runs = std::collections::VecDeque<(u64, std::sync::Arc<[u64]>)>;
static RUNS: RwLock<Runs> = RwLock::new(Runs::new());

pub(super) fn submitted(key: u64) {
    SUBMITTED.with_borrow_mut(|v| v.push(key));
}

pub(super) fn end_field(field: u64) {
    if !on() {
        SUBMITTED.with_borrow_mut(Vec::clear);
        return;
    }
    let mut keys = SUBMITTED.with_borrow_mut(std::mem::take);
    if keys.is_empty() {
        return;
    }
    keys.sort_unstable();
    keys.dedup();
    if let Ok(mut runs) = RUNS.write() {
        if runs.len() >= 32 {
            runs.pop_front();
        }
        runs.push_back((field, keys.into()));
    }
}

/// Display-target moby packets emitted for exactly this field, irrespective
/// of the pose interpolation field or subsequent texture arrivals.
pub fn submitted_at(field: u64) -> Option<std::sync::Arc<[u64]>> {
    RUNS.read().ok()?.iter().rev().find(|r| r.0 == field).map(|r| r.1.clone())
}

/// Rows of an index list that go into its key.
pub const KEY_ROWS: usize = 8;

/// The key of an index list: its length, its VU address (without TOPS) and its first `KEY_ROWS` rows of 4 bytes (FNV-1a).
pub fn key(num: usize, addr: usize, bytes: impl Iterator<Item = u8>) -> u64 {
    let head = [num as u8, (num >> 8) as u8, addr as u8, (addr >> 8) as u8];
    head.into_iter().chain(bytes.take(KEY_ROWS * 4)).fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// One native mesh replaces every retail LOD of that same drawing unit. The
/// pack supplies its packet ranges and index reader. Include the alternate
/// lists in both native ownership and the fallback submission check, even
/// when the native mesh always uses the highest-detail geometry.
pub fn model_keys<T>(
    primary: T,
    other_lods: impl IntoIterator<Item = T>,
    mut read: impl FnMut(T, usize) -> Vec<(usize, usize, Vec<u8>)>,
) -> Vec<u64> {
    let mut keys = Vec::new();
    for lod in std::iter::once(primary).chain(other_lods) {
        for (num, addr, bytes) in read(lod, KEY_ROWS * 4) {
            keys.push(key(num, addr, bytes.into_iter()));
        }
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// Is a moby run that draws with the index list of key `k` one the native picture does not have?
pub(super) fn is_orphan(k: u64) -> bool {
    if !ON.load(Ordering::Relaxed) {
        return false;
    }
    let Ok(s) = SETS.read() else { return false };
    let orphan = !s.iter().any(|g| g.binary_search(&k).is_ok());
    drop(s);
    if orphan {
        log(k);
        if CENSUS.load(Ordering::Relaxed) {
            if let Ok(mut c) = TAKEN.lock() {
                if c.len() < 1 << 14 {
                    c.push(k);
                }
            }
        }
    }
    orphan
}

static CENSUS: AtomicBool = AtomicBool::new(false);
static TAKEN: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

/// Census of the orphan runs (a pack's find-out log; off unless a pack turns it on, R&C1 / R&C2 never do): each orphan run's key is
/// kept until `take_census`.
pub fn set_census(on: bool) {
    CENSUS.store(on, Ordering::Relaxed);
}

/// The keys of the orphan runs since the last call (one entry per run).
pub fn take_census() -> Vec<u64> {
    TAKEN.lock().map(|mut c| std::mem::take(&mut *c)).unwrap_or_default()
}

/// Is the orphan rule fed by a pack (and not switched off)?
pub(super) fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// RAC2_ORPHANLOG: each side buffer (overlay.rs `side_target`) once, by its FRAME word.
pub(super) fn log_side(frame: u64) {
    static LOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*LOG.get_or_init(|| std::env::var_os("RAC2_ORPHANLOG").is_some()) {
        return;
    }
    static SEEN: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut seen) = SEEN.lock() else { return };
    if !seen.contains(&frame) && seen.len() < 32 {
        seen.push(frame);
        eprintln!("side buffer moby run: FRAME fbp {:#x} fbw {}", frame & 0x1ff, frame >> 16 & 0x3f);
    }
}

/// [b74 CC] Find-out: RAC2_RUNLOG=N logs every overlay VU1 run of the `set_native` generations N and N+1 (`log_run`). Off by default.
pub(super) fn runlog() -> bool {
    static N: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let n = *N.get_or_init(|| std::env::var("RAC2_RUNLOG").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0));
    n != 0 && (n..n + 2).contains(&GEN.load(Ordering::Relaxed))
}

/// One `runlog` line: the run's program id, the key of the index list unpacked last, whether a native class holds it, the FRAME word.
pub(super) fn log_run(prog: u8, key: Option<u64>, frame: u64) {
    let native = key.and_then(|k| SETS.read().ok().map(|s| s.iter().any(|g| g.binary_search(&k).is_ok())));
    eprintln!("ovlrun: gen {} prog {prog} key {:#x} native {native:?} fbp {:#x} fbw {}", GEN.load(Ordering::Relaxed), key.unwrap_or(0), frame & 0x1ff, frame >> 16 & 0x3f);
}

fn log(k: u64) {
    // RAC2_ORPHANLOG=1: each key once; =N (N >= 2): each key once from the N-th `set_native` on, with that count.
    static LOG: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    let Some(from) = *LOG.get_or_init(|| std::env::var("RAC2_ORPHANLOG").ok().map(|v| v.trim().parse().unwrap_or(1))) else { return };
    let n_set = GEN.load(Ordering::Relaxed);
    if n_set < from {
        return;
    }
    static SEEN: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut seen) = SEEN.lock() else { return };
    if !seen.contains(&k) && seen.len() < 256 {
        seen.push(k);
        eprintln!("orphan moby run: index list key {k:#x} (native set {n_set})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_model_owns_every_lod_even_with_an_unreadable_variant() {
        let keys = model_keys(1u8, [2, 3, 4], |lod, bytes| {
            assert_eq!(bytes, KEY_ROWS * 4);
            match lod {
                2 => vec![],
                3 => vec![(1, 7, vec![1; 4])], // shared with the first LOD
                _ => vec![(1, 7, vec![lod; 4])],
            }
        });
        let id = |v| key(1, 7, [v; 4].into_iter());
        assert_eq!(keys.len(), 2);
        assert!(keys.contains(&id(1)) && keys.contains(&id(4)));
        assert!(!keys.contains(&id(2)));
    }

    #[test]
    fn key_reads_the_length_the_address_and_eight_rows() {
        let rows = |n: usize| (0..n as u8).collect::<Vec<u8>>();
        let k = key(28, 0x12d, rows(112).into_iter());
        assert_eq!(k, key(28, 0x12d, rows(32).into_iter()), "only the first 8 rows count");
        assert_ne!(k, key(29, 0x12d, rows(112).into_iter()));
        assert_ne!(k, key(28, 0x12e, rows(112).into_iter()));
        assert_ne!(k, key(28, 0x12d, rows(112).into_iter().map(|b| b ^ 1)));
    }

    /// One test for the shared state (the sets are process-wide): off until set, a word stays native for GENS fields, clear turns it off.
    #[test]
    fn a_word_is_native_for_three_generations() {
        clear();
        assert!(!is_orphan(5), "off: nothing is an orphan");
        set_native([5u64, 9].into_iter());
        if !allowed() {
            return;
        }
        assert!(!is_orphan(5) && !is_orphan(9) && is_orphan(7));
        submitted(7);
        submitted(2);
        submitted(7);
        end_field(100);
        end_field(101);
        assert_eq!(&*submitted_at(100).unwrap(), &[2, 7]);
        assert!(submitted_at(101).is_none());
        set_native([7u64].into_iter());
        set_native(std::iter::empty());
        assert!(!is_orphan(5) && !is_orphan(7));
        set_native(std::iter::empty());
        assert!(is_orphan(5) && !is_orphan(7));
        clear();
        assert!(!is_orphan(5));
    }
}
