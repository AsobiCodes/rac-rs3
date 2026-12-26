//! [P83 LIBRARY] The game library made on the player's PC may hold only part of the functions; the rest runs in the interpreter. A hook (PC hook,
//! mod hook point, speed hand) only runs at the entry of a COMPILED function, so a hooked function left out of the library would switch the hook off
//! without a word. Two things after every table build on a level:
//! - `FAULT` line, once per hook and level: the hook's function is in memory but not compiled.
//! - `ORACLE_HOOK_LIST=<file>`: every function with a hook, one line each (level, kind, name, entry, end), for the tool that picks the functions.
use crate::hs_reloc::RelocHand;
use crate::mem::Mem;
use std::collections::HashSet;
use std::io::Write;
use std::sync::Mutex;

/// (level, name, entry): said or written already.
static DONE: Mutex<Option<HashSet<(u32, &'static str, u32)>>> = Mutex::new(None);

fn first(level: u32, name: &'static str, entry: u32) -> bool {
    DONE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert((level, name, entry))
}

fn word(mem: &Mem, a: u32) -> u32 {
    let a = a as usize;
    mem.ram.get(a..a + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
}

/// Where a function can begin: behind `jr ra` and its delay slot, or behind padding.
fn starts(mem: &Mem, a: u32) -> bool {
    word(mem, a - 8) == 0x03e0_0008 || (word(mem, a - 4) == 0 && word(mem, a) != 0)
}

/// `spans`: the compiled functions by entry. While a level is still being loaded none of its own are there, and nothing is said.
/// `found`: the hooks bound in this build (hook, built-in speed hand, entry, end). `all`: every hook asked for.
pub(super) fn report(mem: &Mem, level: u32, range: (u32, u32), spans: &[(u32, u32)], found: &[(&'static RelocHand, bool, u32, u32)], all: &[(&'static RelocHand, bool)]) {
    if level == 0 || found.is_empty() && all.is_empty() {
        return; // the title: its code is never compiled, no hook of ours belongs there
    }
    static LIST: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    if let Some(p) = LIST.get_or_init(|| std::env::var_os("ORACLE_HOOK_LIST").map(Into::into)) {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            for &(h, builtin, entry, end) in found {
                if first(level, h.name, entry) {
                    let _ = writeln!(f, "{level}\t{}\t{}\t{entry:#x}\t{end:#x}", if builtin { "speed" } else { "hook" }, h.name);
                }
            }
        }
    }
    // Speed hands are exact copies: without one the game is slower, not different.
    for &(h, _) in all.iter().filter(|x| !x.1 && !found.iter().any(|f| std::ptr::eq(f.0, x.0))) {
        let r = (h.reloc)();
        let at: Vec<u32> = (range.0 + 8..range.1).step_by(4).filter(|&a| starts(mem, a) && r.matches(mem, a)).take(4).collect();
        let near = |a: u32| spans.get(spans.partition_point(|s| s.0 < a.saturating_sub(0x4_0000))).is_some_and(|s| s.0 < a + 0x4_0000);
        for a in at.into_iter().filter(|&a| near(a) && first(level, h.name, a)) {
            eprintln!("FAULT hook {} not active on level {level}: function {a:#x} is not in the game library", h.name);
        }
    }
}
