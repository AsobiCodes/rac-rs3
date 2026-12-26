//! [b37 WX2] The menu's own 3D model (R&C3 vendor / Weapons page weapon model), drawn by the moby program `MENU_PROG` in a menu field:
//! either in a frozen-screen menu (overlay.rs `menu_3d`) or as an orphan packet (a class the native picture does not hold) whose
//! index list is one of the pack's menu-model keys (`set_keys`). A pack that draws that model natively (`set_native`) gets the
//! moby program's INPUT of each such run (VU1 data memory as the EE's VIF stream left it, `runs_at`), the matrices and lights the
//! game computed, and the run itself is skipped like a world moby's: nothing of it is drawn by the imitated GS.
//! Default off: R&C1 / R&C2 never call the setters, `wanted` is false and overlay.rs takes its old path.
//! Debug: RAC_MENU_VUDUMP=<dir> writes VU1 data memory + VI registers before each menu run and the run's GS output after it (when
//! the run is not skipped), ring of 16 files per kind.
use super::vu1::Vu1;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

static NATIVE: AtomicBool = AtomicBool::new(false);
static DUMPS: AtomicU32 = AtomicU32::new(0);
static KEYS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// This field's runs so far (GS pipe thread), then by field (`publish`).
static CUR: Mutex<Vec<Run>> = Mutex::new(Vec::new());
static RUNS: Mutex<VecDeque<(u64, Arc<Vec<Run>>)>> = Mutex::new(VecDeque::new());
/// Fields kept.
const KEPT: usize = 16;
/// Runs kept per field (the vendor model is 4 runs [C: level 1 field 2560, overlay.rs test]).
const MAX_RUNS: usize = 16;

/// One menu moby run's input.
#[derive(Clone)]
pub struct Run {
    /// VU1 data memory at the MSCAL (1024 qwords).
    pub data: Arc<Vec<[u32; 4]>>,
    pub vi: [u32; 16],
    pub addr: u32,
    pub top: u32,
    pub itop: u32,
    /// The orphan key of the index list unpacked last (orphan.rs `key`), None when unknown.
    pub key: Option<u64>,
}

/// A pack draws the menu model natively: the menu's moby runs are captured and skipped. The only setter: rac3 lib.rs.
pub fn set_native(on: bool) {
    NATIVE.store(on, Ordering::Relaxed);
}

pub fn native() -> bool {
    NATIVE.load(Ordering::Relaxed)
}

/// The pack's menu-model index-list keys (orphan.rs `key` of each list of the class it shows); empty = only frozen-screen runs.
pub fn set_keys(keys: &[u64]) {
    if let Ok(mut k) = KEYS.lock() {
        if k.as_slice() != keys {
            k.clear();
            k.extend_from_slice(keys);
        }
    }
}

/// Is `key` one of the menu model's index lists?
pub fn is_key(key: u64) -> bool {
    KEYS.lock().is_ok_and(|k| k.contains(&key))
}

fn dump_dir() -> Option<&'static std::path::Path> {
    static D: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    D.get_or_init(|| std::env::var_os("RAC_MENU_VUDUMP").map(Into::into)).as_deref()
}

/// Something to do at a menu moby run (native draw or the debug dump).
pub fn wanted() -> bool {
    native() || dump_dir().is_some()
}

/// Before a menu moby run: its input is kept for the field (and dumped in debug).
pub fn before(vu: &Vu1, addr: usize, top: u32, itop: u32, key: Option<u64>) {
    let mut vi = [0u32; 16];
    vi.copy_from_slice(&vu.vi[..16]);
    if let Ok(mut c) = CUR.lock() {
        if c.len() < MAX_RUNS {
            c.push(Run { data: Arc::new(vu.data.clone()), vi, addr: addr as u32, top, itop, key });
        }
    }
    let Some(d) = dump_dir() else { return };
    let n = DUMPS.fetch_add(1, Ordering::Relaxed);
    let mut b: Vec<u8> = vu.data.iter().flat_map(|q| q.iter().flat_map(|w| w.to_le_bytes())).collect();
    b.extend(vu.vi.iter().flat_map(|w| w.to_le_bytes()));
    b.extend([addr as u32, top, itop, n].iter().flat_map(|w| w.to_le_bytes()));
    b.extend(key.unwrap_or(0).to_le_bytes());
    let _ = std::fs::write(d.join(format!("vu_{:02}.bin", n % 16)), b);
}

/// After a menu moby run that was not skipped (debug dump only): its GS output qwords `qs`.
pub fn after(qs: &[u128]) {
    let Some(d) = dump_dir() else { return };
    let n = DUMPS.load(Ordering::Relaxed).wrapping_sub(1);
    let b: Vec<u8> = qs.iter().flat_map(|x| x.to_le_bytes()).collect();
    let _ = std::fs::write(d.join(format!("gs_{:02}.bin", n % 16)), b);
}

/// End of the overlay processing of EE field `field`: its runs (none = no menu model in that field) go to the ring.
pub fn publish(field: u64) {
    let runs = CUR.lock().map(|mut c| std::mem::take(&mut *c)).unwrap_or_default();
    if let Ok(mut r) = RUNS.lock() {
        if r.back().is_some_and(|b| b.0 >= field) {
            r.clear();
        }
        r.push_back((field, Arc::new(runs)));
        while r.len() > KEPT {
            r.pop_front();
        }
    }
}

/// The menu runs of field `field` (Some(empty) = the field had none; None = the field is not in the ring).
pub fn runs_at(field: u64) -> Option<Arc<Vec<Run>>> {
    RUNS.lock().ok().and_then(|r| r.iter().rev().find(|x| x.0 == field).map(|x| x.1.clone()))
}

/// The newest field with menu runs and its runs.
pub fn newest() -> Option<(u64, Arc<Vec<Run>>)> {
    RUNS.lock().ok().and_then(|r| r.iter().rev().find(|x| !x.1.is_empty()).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_runs_and_the_ring_by_field() {
        set_keys(&[7, 9]);
        assert!(is_key(9) && !is_key(8));
        publish(10);
        assert!(runs_at(10).is_some_and(|r| r.is_empty()), "a field without runs is known and empty");
        assert!(runs_at(11).is_none());
        for f in 11..11 + KEPT as u64 + 3 {
            publish(f);
        }
        assert!(runs_at(10).is_none(), "old fields leave the ring");
        publish(5);
        assert!(runs_at(5).is_some() && runs_at(20).is_none(), "an older field (a reload) starts the ring again");
        set_keys(&[]);
    }
}
