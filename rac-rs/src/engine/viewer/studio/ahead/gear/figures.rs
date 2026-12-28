//! Warm small installed figures that can arrive in groups. The caller
//! chooses the actual path, including any overlay or variant, as usual.
//! No decoded class, joint mapping, or texture binding is shared.
use super::{Cache, Entry, MANIFEST, Request, Stamp, hulls, read_packed};
use std::fs::File;
use std::io::Read;
use std::sync::{Arc, Mutex};

const ROOM: usize = 64 << 20;
pub(super) const FILE: u64 = 1 << 20;
const ROWS: usize = 2048;
const LIMIT: usize = 512;

pub(super) fn enabled() -> bool { crate::devtune::f32("form_arrive", 0.) > 0.5 }

fn current(cache: &Cache, job: &Request) -> bool {
    cache.serial == job.serial && crate::serve::generation() == job.generation
}

pub(super) fn warm(store: &Mutex<Cache>, job: &Request) {
    let root = job.root.join("figures").join(job.tiers[0]);
    let Ok(file) = File::open(root.join("index.tsv")) else { return };
    let mut keys = String::new();
    if file.take(MANIFEST + 1).read_to_string(&mut keys).is_err() || keys.len() > MANIFEST as usize {
        return;
    }
    let mut left = ROOM;
    let mut slots = LIMIT;
    // Style 36 frequently appears in multi-part sets. Give its small
    // pieces first choice, then spend remaining room on other styles.
    for grouped in [true, false] {
        let mut candidates = Vec::new();
        for row in keys.lines().take(ROWS) {
            let mut cols = row.trim_start_matches('\u{feff}').split_ascii_whitespace();
            let Some(id) = cols.next().and_then(|v| u64::from_str_radix(v, 16).ok()) else { continue };
            let Some(style @ 32..=38) = cols.nth(1).and_then(|v| v.parse::<u32>().ok()) else { continue };
            if (style == 36) != grouped { continue; }
            {
                let Ok(cache) = store.lock() else { return };
                if !current(&cache, job) { return; }
            }
            let path = root.join(format!("{id:016x}.mesh"));
            let Some(stamp) = Stamp::read(&path) else { continue };
            if (44..=FILE).contains(&stamp.size()) && stamp.packed <= 2 * FILE {
                candidates.push((id, stamp));
            }
        }
        candidates.sort_unstable_by_key(|(id, stamp)| (stamp.size(), *id));
        for (id, stamp) in candidates {
            if slots == 0 { return; }
            if stamp.size() > left as u64 { break; }
            let path = root.join(format!("{id:016x}.mesh"));
            {
                let Ok(cache) = store.lock() else { return };
                if !current(&cache, job) { return; }
                if cache.files.contains_key(&path) { continue; }
            }
            let Some(bytes) = read_packed(&path, &stamp) else { continue };
            if bytes.capacity() > left
                || &bytes[..8] != b"DETAIL01" || bytes[8..16] != id.to_le_bytes()
                || Stamp::read(&path).as_ref() != Some(&stamp)
            {
                continue;
            }
            left -= bytes.capacity();
            let hull = if job.hulls { hulls::warm(&path, &bytes, left) } else { None };
            let Ok(mut cache) = store.lock() else { return };
            if !current(&cache, job) { return; }
            slots -= 1;
            cache.files.insert(path, Entry { stamp, bytes: Arc::new(bytes) });
            if let Some((path, parsed, cost)) = hull {
                left -= cost;
                cache.hulls.insert(path, parsed);
            }
        }
    }
}
