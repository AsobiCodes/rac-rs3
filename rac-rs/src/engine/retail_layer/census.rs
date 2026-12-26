//! Find-out: who still draws the retail 2D UI, field by field (`RAC_UI_CENSUS=60-64,90`). The pack reports every call of a 2D draw
//! routine with its callers (`call`), the console every flat draw it takes or turns away (`draw`); one line per kind, caller and field.
use ee_oracle::cpu::Cpu;
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

type Rows = BTreeMap<(u64, String), u32>;
static ROWS: Mutex<Rows> = Mutex::new(Rows::new());

fn fields() -> &'static [(u64, u64)] {
    static F: OnceLock<Vec<(u64, u64)>> = OnceLock::new();
    F.get_or_init(|| std::env::var("RAC_UI_CENSUS").map(|v| v.split(',').filter_map(|p| {
        let (a, b) = p.trim().split_once('-').unwrap_or((p.trim(), p.trim()));
        Some((a.parse().ok()?, b.parse().ok()?))
    }).collect()).unwrap_or_default())
}

pub fn on(field: u64) -> bool {
    fields().iter().any(|&(a, b)| (a..=b).contains(&field))
}

fn add(field: u64, line: String) {
    *ROWS.lock().unwrap_or_else(|e| e.into_inner()).entry((field, line)).or_default() += 1;
}

/// Prints what is older than two fields (both sides are done with it then).
pub fn begin(field: u64) {
    if fields().is_empty() { return }
    let mut rows = ROWS.lock().unwrap_or_else(|e| e.into_inner());
    let keep = rows.split_off(&(field.saturating_sub(6), String::new()));
    for ((f, line), n) in std::mem::replace(&mut *rows, keep) {
        eprintln!("ui-census f={f} n={n} {line}");
    }
}

/// The words of the stack that are return addresses, innermost first (a word whose second word before is a call).
fn callers(c: &Cpu) -> String {
    let r = &c.mem.ram;
    let word = |a: u32| r.get(a as usize..a as usize + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let mut out = format!("{:x}", c.g(31) as u32);
    let sp = c.g(29) as u32 & 0x01ff_fff8;
    let mut n = 0;
    for a in (sp..sp + 0x900).step_by(8) {
        let Some(v) = word(a).filter(|v| v & 3 == 0 && (0x10_0000..0x60_0000).contains(v)) else { continue };
        let Some(w) = word(v - 8) else { continue };
        if w >> 26 == 3 || (w >> 26 == 0 && w & 0x3f == 9) {
            out += &format!(",{v:x}");
            n += 1;
            if n == 9 { break }
        }
    }
    out
}

pub fn call(c: &Cpu, field: u64, routine: &str, cut: bool) {
    if on(field) {
        add(field, format!("ee {} {routine} from={}", if cut { "cut" } else { "DRAWN" }, callers(c)));
    }
}

pub fn draw(field: u64, what: &str, caller: u64, taken: Option<&str>) {
    if on(field) {
        add(field, match taken { Some(k) => format!("gs taken {what} {caller:x} as={k}"), None => format!("gs turned-away {what} {caller:x}") });
    }
}
