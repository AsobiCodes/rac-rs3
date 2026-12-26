//! The game's aiming sight, read where the game asks for it (its strip routine's arguments), so that under Modern 3.0 the strip itself is
//! never made: place, size, turn, tint and the picture's id at the call, the picture's texels from the game's own texture table.
use super::rd;
use ee_oracle::cpu::Cpu;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// One strip the game asked for. Corners in UV corner order, raw 12.4 screen units, as the strip would have carried them.
#[derive(Clone, PartialEq, Debug)]
pub struct Strip {
    pub xy: [[f32; 2]; 4],
    pub uv: [f32; 4],
    pub colour: [f32; 4],
    pub tex0: u64,
    /// The indexed picture and its palette.
    pub art: Option<(Vec<u32>, Vec<u32>)>,
}
const N: usize = 16;
static RING: Mutex<[(u64, Vec<Strip>); N]> = Mutex::new([const { (0, Vec::new()) }; N]);
static TABLE: AtomicU32 = AtomicU32::new(0);
static LAST: AtomicU32 = AtomicU32::new(u32::MAX);

/// The address an instruction pair `lui` / `lw|addiu` of the routine names (data moves from map to map, the code does not).
fn named(ram: &[u8], hi: u32, lo: u32) -> Option<u32> {
    let (h, l) = (rd(ram, hi)?, rd(ram, lo)?);
    (h >> 26 == 0x0f && matches!(l >> 26, 0x09 | 0x23)).then(|| (h << 16).wrapping_add_signed(l as i16 as i32))
}

/// Entry of the game's "make this texture ready" routine: which picture the next strip shows.
pub(super) fn texture(c: &Cpu) {
    TABLE.store(c.pc, Relaxed);
    LAST.store(c.g(4) as u32, Relaxed);
}

fn art(ram: &[u8]) -> Option<(Vec<u32>, Vec<u32>)> {
    let (code, id) = (TABLE.load(Relaxed), LAST.load(Relaxed));
    if code == 0 || id >= 0x400 { return None; }
    let row = named(ram, code + 0x408, code + 0x410)? + 16 * id;
    let base = rd(ram, named(ram, code + 0x4f4, code + 0x4f8)?)?;
    let at = rd(ram, row + 8)?;
    if rd(ram, row + 12)? & 0xffff != 0x0606 { return None; }
    let words = |a: u32, n: u32| -> Option<Vec<u32>> {
        Some(ram.get(a as usize..(a + 4 * n) as usize)?.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect())
    };
    Some((words(base + (at & 0xffff) * 64, 1024)?, words(base + (at >> 16) * 64, 256)?))
}

/// Entry of the strip routine. Its own sum: middle + down * (1 - f18 or -f18) + right * (f17 or -(1 - f17)), turned by f16.
pub(super) fn strip(c: &Cpu, pic: u64) {
    let ram = &c.mem.ram;
    let f = |i: usize| f32::from_bits(c.f[i]);
    let tex0 = c.g(6);
    if c.g(7) as u32 != 0xfffff3 || (tex0 >> 20) & 0x3fff != 0x1993 { return; }
    let Some(origin) = [(0x2c8, 0x2cc), (0x2bc, 0x2c0)].map(|(h, l)| named(ram, c.pc + h, c.pc + l).and_then(|a| rd(ram, a))).into_iter()
        .collect::<Option<Vec<_>>>() else { return };
    let (sin, cos) = f(16).sin_cos();
    let (w, h, u, v) = (f(14), f(15), f(17), f(18));
    let down = [h * sin, h * cos];
    let right = [w * cos, -w * sin];
    let corner = |a: f32, b: f32| -> [f32; 2] {
        std::array::from_fn(|k| (origin[k] as i32 + ((f(12 + k) + a * down[k] + b * right[k]) * 16.) as i32 - 8) as f32)
    };
    let side = |n: u64, turned: u64| {
        let far = (n as u32 & 0x3ff) as f32 / 64.;
        if turned & 0xff != 0 { [far, 1. / 64.] } else { [1. / 64., far] }
    };
    let ([u0, u1], [v0, v1]) = (side(c.g(4), c.g(9)), side(c.g(5), c.g(10)));
    let s = Strip {
        xy: [corner(1. - v, u - 1.), corner(1. - v, u), corner(-v, u), corner(-v, u - 1.)],
        uv: [u0, v0, u1, v1],
        colour: (c.g(8) as u32).to_le_bytes().map(|b| b as f32 / 128.),
        tex0,
        art: art(ram),
    };
    let mut ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    let slot = &mut ring[pic as usize % N];
    if slot.0 != pic { *slot = (pic, Vec::new()); }
    if slot.1.len() < 64 { slot.1.push(s); }
}

/// Every strip the draw list of this field holds, in the game's order. The game asks one field ahead: the list drawn in a field was made in
/// the one before (measured over 222 fields with RAC3_SIGHT_CHECK).
pub fn of(field: u64) -> Vec<Strip> {
    let field = field.wrapping_sub(1);
    let ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    let slot = &ring[field as usize % N];
    if slot.0 == field { slot.1.clone() } else { Vec::new() }
}
