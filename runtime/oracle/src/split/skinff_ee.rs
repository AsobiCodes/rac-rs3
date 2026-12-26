//! Stand-in of our own for a file that is made from the disc (feature `split`: the game's code comes from the library, gamelib.rs). Never matches.
use super::*;
type St = super::St<Regs>;
pub const PASS_INSNS: u64 = 1;
pub const PASS_STORES: usize = 1;
pub const LOOP_END: u32 = 0;
pub const BLOCKS: [u32; 5] = [0; 5];
pub struct Regs;
impl Regs {
    pub fn load(_: &[u128; 32]) -> Regs {
        Regs
    }
    pub fn store(&self, _: &mut [u128; 32]) {}
}
pub fn block_0(_: &mut St) -> (bool, u64, u32) {
    (false, 0, 0)
}
pub fn block_1(_: &mut St) -> (bool, u64, u32) {
    (false, 0, 0)
}
pub fn block_2(_: &mut St) -> (bool, u64, u32) {
    (false, 0, 0)
}
pub fn block_3(_: &mut St) -> (bool, u64, u32) {
    (false, 0, 0)
}
pub fn block_4(_: &mut St) -> (bool, u64, u32) {
    (false, 0, 0)
}
