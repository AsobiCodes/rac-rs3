//! Stand-in of our own for a file that is made from the disc (feature `split`: the game's code comes from the library, gamelib.rs). Never matches.
use crate::vu0aot::*;
pub struct Res {
    pub fu: V,
    pub fm: u32,
    pub park: usize,
    pub pairs: u64,
    pub ok: bool,
}
pub unsafe fn resume(park: usize, _: usize, _: &mut [V; 32], _: *mut u8, _: &mut [u32; 32], acc: &mut V) -> Res {
    Res { fu: *acc, fm: 0, park, pairs: 0, ok: false }
}
/// Empty: `skin_ok` never lets a loop in.
pub const VI02_WAITS: [usize; 0] = [];
