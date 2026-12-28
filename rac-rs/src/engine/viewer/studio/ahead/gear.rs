//! Optional installed equipment and small indexed figures. A single worker handles the latest
//! manifest. The render thread never joins it or waits for a cache lock.
//! The normal reader still picks a tier and validates all class-dependent data.
use std::collections::HashMap;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

mod figures;
mod hulls;
pub(in crate::viewer::studio) use hulls::hull;

const ROOM: usize = 88 << 20;
const MAX_KEYS: usize = 512;
const MANIFEST: u64 = 256 << 10;
const MAX_FILE: u64 = 16 << 20;

#[derive(Clone, PartialEq)]
struct Stamp {
    packed: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    header: [u8; 24],
}

impl Stamp {
    fn read(path: &Path) -> Option<Self> {
        // A loose replacement (or a failure to determine its presence)
        // always goes through slim::read, including its repair fallback.
        if std::fs::metadata(path).err()?.kind() != ErrorKind::NotFound { return None; }
        Self::open_packed(path).map(|(stamp, _)| stamp)
    }

    fn open_packed(path: &Path) -> Option<(Self, File)> {
        let mut file = File::open(crate::slim::small(path)).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || !(24..=MAX_FILE).contains(&meta.len()) { return None; }
        let mut header = [0; 24];
        file.read_exact(&mut header).ok()?;
        if &header[..8] != b"RACSLIM1" { return None; }
        Some((Self {
            packed: meta.len(), modified: meta.modified().ok()?, created: meta.created().ok(), header,
        }, file))
    }

    fn size(&self) -> u64 { u64::from_le_bytes(self.header[8..16].try_into().unwrap()) }
}

struct Entry {
    stamp: Stamp,
    bytes: Arc<Vec<u8>>,
}

struct Request {
    root: PathBuf,
    equipment: bool,
    figures: bool,
    hulls: bool,
    tiers: [&'static str; 2],
    generation: u64,
    serial: u64,
}

#[derive(Default)]
struct Cache {
    serial: u64,
    generation: u64,
    running: bool,
    pending: Option<Request>,
    files: HashMap<PathBuf, Entry>,
    hulls: HashMap<PathBuf, hulls::Cached>,
}

// Profiles can be reloaded and old Profile references deliberately survive.
// Keep the large byte cache outside those profiles, with one owner per process.
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

pub(in crate::viewer::studio) fn start(root: &Path, tiers: [&'static str; 2]) {
    let equipment = crate::devtune::f32("gear_ahead", 0.) > 0.5;
    let figures = figures::enabled();
    let hulls = figures && hulls::enabled();
    if !equipment && !figures { return; }
    let store = CACHE.get_or_init(Default::default);
    let Ok(mut cache) = store.lock() else { return };
    cache.serial = cache.serial.wrapping_add(1);
    let serial = cache.serial;
    cache.pending = Some(Request {
        root: root.to_owned(), tiers, equipment, figures, hulls, generation: crate::serve::generation(), serial,
    });
    if cache.running { return; }
    cache.running = true;
    if std::thread::Builder::new().name("gear-ahead".into()).stack_size(2 << 20)
        .spawn(move || worker(store)).is_err()
    {
        cache.running = false;
        cache.pending = None;
    }
}

fn worker(store: &Mutex<Cache>) {
    crate::hot::idle();
    loop {
        let (job, old) = {
            let Ok(mut cache) = store.lock() else { return };
            let Some(job) = cache.pending.take() else {
                cache.running = false;
                return;
            };
            cache.generation = job.generation;
            let old = (std::mem::take(&mut cache.files), std::mem::take(&mut cache.hulls));
            (job, old)
        };
        drop(old);
        if job.equipment { warm(store, &job); }
        if job.figures { figures::warm(store, &job); }
    }
}

// Bound the actual source read, not only its earlier metadata. A repair or
// loose replacement during prefetch must not supply a larger allocation or
// a different header. slim::decode returns the expected CRC, so check the
// decoded bytes here just as slim::read does.
fn read_packed(path: &Path, stamp: &Stamp) -> Option<Vec<u8>> {
    let mut file = File::open(crate::slim::small(path)).ok()?;
    let mut packed = vec![0; stamp.packed as usize];
    file.read_exact(&mut packed).ok()?;
    unpack(&packed, stamp)
}

fn unpack(packed: &[u8], stamp: &Stamp) -> Option<Vec<u8>> {
    if packed[..24] != stamp.header { return None; }
    let parts = u32::from_le_bytes(stamp.header[20..24].try_into().ok()?);
    if !(1..=64).contains(&parts) { return None; }
    let (bytes, crc) = crate::slim::decode(packed).ok()?;
    (bytes.len() as u64 == stamp.size() && crc32fast::hash(&bytes) == crc).then_some(bytes)
}

fn warm(store: &Mutex<Cache>, job: &Request) {
    let root = job.root.join("detail");
    let Ok(file) = File::open(root.join("keys.tsv")) else { return };
    let mut keys = String::new();
    if file.take(MANIFEST + 1).read_to_string(&mut keys).is_err() || keys.len() > MANIFEST as usize {
        return;
    }
    let mut left = ROOM;
    let ids = keys.lines().filter_map(|s| u64::from_str_radix(s.split_whitespace().next()?, 16).ok());
    for id in ids.take(MAX_KEYS) {
        let name = format!("{id:016x}.mesh");
        for tier in job.tiers {
            let path = root.join(tier).join(&name);
            {
                let Ok(cache) = store.lock() else { return };
                if cache.serial != job.serial || crate::serve::generation() != job.generation { return; }
                if cache.files.contains_key(&path) { break; }
            }
            // Warm at most one tier per ID. Missing preferred files may
            // use the fallback. Never replace or bypass a loose override.
            if path.exists() { break; }
            let Some(stamp) = Stamp::read(&path) else { continue };
            if !(44..=MAX_FILE).contains(&stamp.size()) || stamp.size() + stamp.packed > left as u64 { break; }
            let Some(bytes) = read_packed(&path, &stamp) else { continue };
            if bytes.capacity() > left
                || &bytes[..8] != b"DETAIL01" || bytes[8..16] != id.to_le_bytes()
                || Stamp::read(&path).as_ref() != Some(&stamp)
            {
                continue;
            }
            left -= bytes.capacity();
            let Ok(mut cache) = store.lock() else { return };
            if cache.serial != job.serial || crate::serve::generation() != job.generation { return; }
            cache.files.insert(path, Entry { stamp, bytes: Arc::new(bytes) });
            break;
        }
    }
}

pub(in crate::viewer::studio) fn get(path: &Path, size: u64) -> Option<Arc<Vec<u8>>> {
    if crate::devtune::f32("gear_ahead", 0.) <= 0.5 { return None; }
    hit(path, Some(size))
}

pub(in crate::viewer::studio) fn figure(path: &Path) -> Option<Arc<Vec<u8>>> {
    if !figures::enabled() { return None; }
    // Stamp includes the exact same size header as slim::size. No need to
    // open the file twice on a hit. Misses still use the ordinary reader.
    hit(path, None)
}

fn hit(path: &Path, size: Option<u64>) -> Option<Arc<Vec<u8>>> {
    let label = if size.is_some() { "gear_hit" } else { "figure_hit" };
    verified(path, label, |cache| {
        let entry = cache.files.get(path)?;
        if size.is_some_and(|n| entry.stamp.size() != n) { return None; }
        Some((entry.stamp.clone(), entry.bytes.clone()))
    })
}

// Hold the cache lock only while borrowing the selected entry. A profile
// switch or a new worker request during the stamp read invalidates the hit.
fn verified<T>(path: &Path, label: &'static str, select: impl FnOnce(&Cache) -> Option<(Stamp, T)>) -> Option<T> {
    let store = CACHE.get()?;
    let start = crate::viewer::profile::on().then(std::time::Instant::now);
    let generation = crate::serve::generation();
    let ((stamp, value), serial) = {
        let cache = store.try_lock().ok()?;
        if cache.pending.is_some() || cache.generation != generation { return None; }
        (select(&cache)?, cache.serial)
    };
    if Stamp::read(path)? != stamp { return None; }
    let cache = store.try_lock().ok()?;
    if cache.serial != serial || crate::serve::generation() != generation { return None; }
    drop(cache);
    if let Some(start) = start {
        crate::viewer::profile::span_add(label, start.elapsed().as_secs_f32() * 1000.);
    }
    Some(value)
}
