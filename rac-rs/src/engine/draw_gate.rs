//! Pack-supplied draw interception at verified recompiled entries.
//! The predicate runs on the game thread, before any instruction of the draw.
//! A declined hand falls through to the entire original routine.
use ee_oracle::{cpu::Cpu, rec::{self, Hand}};
use std::sync::OnceLock;

pub struct Row {
    pub entry: u32,
    pub len: u32,
    pub hash: u64,
    /// Optional return address for a shared renderer with unrelated callers.
    pub from: Option<u32>,
    pub kind: &'static str,
    pub owned: Owned,
    /// Non-drawing work of a mixed function. None for a void draw leaf.
    pub logic: Option<fn(&mut Cpu)>,
}

pub type Owned = fn(&Cpu, &'static str) -> Option<u64>;

static GATE: OnceLock<Vec<Row>> = OnceLock::new();

/// Install once before building dispatch. The oracle checks the entire span
/// against RAM when overlays change. No hands are installed by default.
pub fn register(mut rows: Vec<Row>) {
    GATE.get_or_init(|| {
        rows.sort_by_key(|r| (r.entry, r.hash));
        let mut hands: Vec<Hand> = rows.iter().map(|r| Hand {
            entry: r.entry, end: r.entry + r.len, hash: r.hash, est: 2, f: intercept,
        }).collect();
        hands.dedup_by_key(|h| (h.entry, h.hash, h.end));
        rec::register_hand(Box::leak(hands.into_boxed_slice()));
        rows
    });
}

pub fn diagnostic() -> bool {
    static TRACE: OnceLock<bool> = OnceLock::new();
    *TRACE.get_or_init(|| std::env::var_os("RAC_E36_HUD").is_some()
        && std::env::var_os("RAC_TEST_WINDOW").is_some())
}

/// Interpreted overlay calls never run the compiled entry check. The kernel's
/// hand-only rule falls through unless rec bound a real code-matched hand.
/// Install on each restored CPU, without replacing an existing kernel rule.
pub fn bind(c: &mut Cpu) {
    let Some(rows) = GATE.get() else { return };
    let Some(k) = c.cold.as_mut() else { return };
    if diagnostic() {
        // Kernel trace runs BEFORE hand dispatch, including on an unbound overlay.
        // Observe independent PAL wheel parents and layout, even with no gate row.
        for pc in [0x41e4b8u32,0x4d04a8,0x411cd8,0x51c2c0,0x41bea8] {
            k.trace.insert(pc,u32::MAX);
            k.hooked[(pc>>2) as usize]=true;
            c.stub_bits[(pc>>8) as usize] |= 1<<((pc>>2)&63);
        }
    }
    for row in rows {
        let pc = row.entry;
        if diagnostic() {k.trace.insert(pc,u32::MAX);}
        let i = (pc >> 2) as usize;
        if let std::collections::hash_map::Entry::Vacant(slot) = k.rules_ret.entry(pc) {
            slot.insert(ee_oracle::cold::RET_HAND_ONLY);
            k.hooked[i] = true;
            c.stub_bits[i >> 6] |= 1 << (i & 63);
        }
        if diagnostic() && row.kind == "hud-group" && c.rec.as_ref().is_some_and(|t| t.has_real_hand(pc)) {
            eprintln!("gate37 bound pc={pc:#010x} interpreter={}", k.hooked[i]);
        }
    }
}

fn intercept(c: &mut Cpu) -> bool {
    let Some(rows) = GATE.get() else { return false };
    let pc = c.pc;
    let ra = c.g(31) as u32;
    let first = rows.partition_point(|r| r.entry < pc);
    let rows = &rows[first..];
    let rows = &rows[..rows.partition_point(|r| r.entry == pc)];
    if diagnostic() && rows.first().is_some_and(|r| r.kind == "hud-group" || r.kind.starts_with("wheel-")) {
        eprintln!("gate37 entry={pc:#010x} ra={ra:#010x} a0={:#010x}", c.g(4) as u32);
    }
    let shared = rows.first().zip(rows.last()).is_some_and(|(a,b)| a.hash != b.hash || a.len != b.len);
    // A strict pack owns the decision before any legacy replacement veto.
    if let Some(skip) = (crate::pack::get().retail_entry)(c,rows) { return skip; }
    let mut candidates = rows.iter().filter(|r| r.kind != "retail-layer");
    let Some(row) = candidates.find(|r| r.from.is_none_or(|a| a == ra) &&
        // Different overlays can put different routines at the same PC.
        (!shared
            || rec::hash(&c.mem, pc, pc + r.len) == r.hash)) else {
        if diagnostic(){eprintln!("gate38 unmatched pc={pc:x} ra={ra:x}");}
        return false
    };
    if diagnostic() {eprintln!("gate38 dispatch={} worker={:?} pc={pc:x} ra={ra:x} loader={} hold={} exit={} hp={}",row.kind,std::thread::current().id(),
        c.mem.rd32(0x1d4b48),c.mem.rd32(0x1d4b4c),c.mem.rd32(0x1d6674),c.mem.rd32(0x1a7430));}
    let Some(field) = (row.owned)(c, row.kind) else {
        if diagnostic(){eprintln!("gate38 refused={} pc={pc:x} ra={ra:x}",row.kind);}
        return false
    };
    if let Some(logic) = row.logic { logic(c); }
    eprintln!("draw-gate: skip field={field} kind={} entry={pc:#010x} ra={ra:#010x}", row.kind);
    true
}
