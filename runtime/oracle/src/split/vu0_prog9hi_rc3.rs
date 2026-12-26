//! Stand-in of our own for a file that is made from the disc (feature `split`: the game's code comes from the library, gamelib.rs). Never matches.
use crate::cpu::Cpu;
pub const NODES: usize = 0;
pub const BASE: usize = 0xc80;
pub static PROG9HI_RC3: [u8; 0] = [];
pub fn entry_node(_: usize) -> Option<u32> {
    None
}
pub fn park_reg(_: usize) -> Option<usize> {
    None
}
impl Cpu {
    pub(crate) fn vu0_prog9hi_rc3_run<const COV: bool>(&mut self, _: u32) -> Result<(u64, u64, usize, bool), String> {
        Err("no game library".into())
    }
}
