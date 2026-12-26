//! R&C3's controller. R&C3 links Sony's standard libpad (R&C1 and R&C2 used a library with one read function, the generic
//! `Addrs::pad_read` stub); its functions read the pad's state from a DMA area the IOP module padman refreshes each vblank, and
//! talk to padman by RPC (sid 0x80000100, always fno 1, the command in word 0 of the 0x80-byte buffer 0x15bd80, which is also
//! the reply). The IOP is not emulated, so:
//! - `frame` (a host stub at padGetDmaStr 0x12f2a0, the one function every libpad reader calls first) writes what padman would
//!   have written for a connected DualShock 2 in analog mode with pressure buttons into both frames of the pad's area, then
//!   lets the retail function run. Port 0 slot 0 only; every other pad stays "disconnected" (the zeroed area).
//! - `rpc` answers padman's commands: "done" where libpad reads a result.
//!
//! Read in the boot program [C] (rac3/extracted/rc3_boot.ram): pad table 0x15bb90, entry = port * 0x70 + slot * 0x1c
//! {+0 area, +4 its second half, +8 IOP stat buffer, +0xc last DMA id, +0x10 opened}; scePadInit 0x12ec.. (wants padman
//! version 4.x from command 0x12, else it prints a mismatch and never inits), scePadPortOpen 0x12f0b8, padGetDmaStr 0x12f2a0,
//! scePadRead 0x12f3f8, scePadGetState 0x12f470, scePadGetReqState 0x12f5a8, scePadInfoAct 0x12f608, scePadInfoMode 0x12f728,
//! scePadSetMainMode 0x12f860 (result at +0x14), scePadSetActDirect 0x12f918, scePadSetActAlign 0x12f9e0 (+0x14),
//! padGetButtonMask 0x12fab8 (+0xc), padSetButtonInfo 0x12fb68 (+0x10), scePadInfoPressMode 0x12fc18, scePadEnterPressMode
//! 0x12fc78, padGetModVersion 0x12fce8 (+0xc). The game's pad state machine: 0x3a3b40.
use crate::cpu::Cpu;

/// padman's RPC server.
pub const SID: u32 = 0x8000_0100;
/// libpad's table of pads.
pub const TABLE: u32 = 0x15bb90;
/// padGetDmaStr(port, slot, dst) and its first four code words.
pub const GET_DMA: u32 = 0x12f2a0;
pub const GET_DMA_SIG: [u32; 4] = [0x27bd_ffb0, 0xffb2_0020, 0xffb1_0010, 0x00c0_902d];
/// Where padman's actuator buffer is said to be in IOP RAM (scePadSetActDirect copies 32 bytes there with sceSifSetDma; nobody
/// reads them back). Below the IOP data cache (rc2::IOP_CACHE_BASE).
pub const IOP_STAT: u32 = 0x7_ff00;

/// Registers the host stub (cold boot and state load).
pub fn install(c: &mut Cpu) {
    c.add_host_stub(GET_DMA, "rc3 padGetDmaStr (DualShock 2 frame)", GET_DMA_SIG, frame);
}

/// One frame of padman's pad area (struct pad_data, 0x80 bytes) for a connected DualShock 2: data[0] 0 (ok), data[1] 0x79
/// (analog + pressure, 9 words follow), then the 18 bytes of `pad` (buttons active low, right x / y, left x / y, 12 pressures).
pub fn pad_frame(pad: &[u8; 18], count: u32) -> [u8; 0x80] {
    let mut f = [0u8; 0x80];
    f[1] = 0x79;
    f[2..20].copy_from_slice(pad);
    // actData[2]: {function, sub function, size, current} of the small and the big motor
    f[0x30..0x34].copy_from_slice(&[1, 2, 0, 10]);
    f[0x34..0x38].copy_from_slice(&[1, 1, 1, 20]);
    // modeTable: digital 4, analog 7
    f[0x50] = 4;
    f[0x52] = 7;
    f[0x58..0x5c].copy_from_slice(&count.to_le_bytes());
    f[0x60] = 20; // length of data
    f[0x64] = 3; // modeConfig: queried and ready
    f[0x65] = 0x79; // modeCurId
    f[0x66] = 3; // model: DualShock 2
    f[0x67] = 1; // buttonDataReady
    f[0x68] = 2; // nrOfModes
    f[0x69] = 1; // modeCurOffs (analog)
    f[0x6a] = 2; // nrOfActuators
    f[0x70] = 6; // state: stable
    f[0x71] = 0; // reqState: complete
    f[0x72] = 1; // currentTask: query done
    f
}

/// The host stub at padGetDmaStr: refreshes the area of port 0 slot 0, then the retail function runs (false).
fn frame(c: &mut Cpu) -> bool {
    let (port, slot) = (c.g(4) as u32, c.g(5) as u32);
    if port != 0 || slot != 0 {
        return false;
    }
    let area = c.mem.rd32(TABLE) & 0x01ff_ffff;
    let Some(pad) = c.pad else { return false };
    if !(0x10_0000..0x01ff_ff00).contains(&area) {
        return false;
    }
    // the retail function takes the frame with the higher counter: both get the same bytes and a rising counter
    let count = c.mem.rd32(area + 0x58).max(c.mem.rd32(area + 0xd8)).wrapping_add(1);
    let f = pad_frame(&pad, count);
    for half in 0..2u32 {
        for (k, b) in f.iter().enumerate() {
            c.mem.wr8(area + half * 0x80 + k as u32, *b);
        }
    }
    false
}

/// What padman's command `cmd` leaves in the buffer: (offset, value) of the result word libpad reads back, if any.
pub fn reply(cmd: u32) -> Option<(u32, u32)> {
    Some(match cmd {
        0x01 => (0x0c, 1),             // open port
        0x06..=0x08 => (0x14, 1),      // set main mode, set actuators direct, set actuator alignment
        0x09 => (0x0c, 0x3_ffff),      // button mask: every button is pressure sensitive
        0x0a => (0x10, 1),             // set button info (enter pressure mode)
        0x0c => (0x0c, 2),             // ports
        0x0d => (0x0c, 1),             // slots of a port (no multitap)
        0x0e | 0x0f | 0x10 => (0x0c, 1), // close port, end, init
        0x12 => (0x0c, 0x0400),        // module version: scePadInit wants 4.x
        _ => return None,
    })
}

/// A call to padman (`rpc_reply_rc2`): the arguments stay in the buffer (send = recv), only the result word is written.
pub fn rpc(c: &mut Cpu, send: u32, recv: u32) {
    if send == 0 || recv == 0 {
        return;
    }
    let cmd = c.mem.rd32(send);
    if let Some((off, v)) = reply(cmd) {
        c.mem.wr32(recv + off, v);
    }
    if cmd == 1 {
        c.mem.wr32(recv + 0x14, IOP_STAT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_is_a_dualshock() {
        let mut pad = [0u8; 18];
        pad[0] = 0xff;
        pad[1] = 0xbf; // cross held
        pad[2..6].copy_from_slice(&[0x80; 4]);
        let f = pad_frame(&pad, 7);
        assert_eq!((f[0], f[1]), (0, 0x79));
        assert_eq!(&f[2..4], &[0xff, 0xbf]);
        assert_eq!(((f[1] & 0xf) as usize) * 2 + 2, f[0x60] as usize);
        assert_eq!(u32::from_le_bytes(f[0x58..0x5c].try_into().unwrap()), 7);
        assert_eq!((f[0x70], f[0x71], f[0x72]), (6, 0, 1));
        // scePadInfoMode: current id 7, table entry of the current offset 7
        assert_eq!(f[0x65] >> 4, 7);
        assert_eq!(f[0x50 + 2 * f[0x69] as usize], 7);
    }

    #[test]
    fn replies() {
        assert_eq!(reply(0x12), Some((0x0c, 0x0400)));
        assert_eq!(reply(6), Some((0x14, 1)));
        assert_eq!(reply(8), Some((0x14, 1)));
        assert_eq!(reply(0x0a), Some((0x10, 1)));
        assert_eq!(reply(0x18), None);
    }
}
