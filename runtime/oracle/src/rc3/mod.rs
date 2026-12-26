//! R&C3 (PAL SCES_524.56, VER 1.00): the game profile of the oracle. R&C3's boot program is a sibling of R&C2's (the same
//! engine generation and SDK at other addresses; the boot ELF on the disc is a small unpacker at 0x800000 that copies the real
//! program to 0x100000.. and jumps to its entry 0x13ada8, which the interpreter simply runs). The oracle treats R&C3 as part of
//! the R&C2 family (`ver::rc2()` is true): every R&C2 path runs, and the `rc2::` accessors (`addrs()`, `level_addr()`, `mc()`,
//! `cd()`, `hooks()`, `stubs()`) hand out the values below while `ver::rc3()`. Found by masked-code matches against R&C2
//! (our own tool; table and evidence our notes). Facts: rac3/README.md.
//! An address that is not known yet is NONE (never a pc, never read): the path that needs it simply does not fire.

/// Never a pc and never a mapped data address: the placeholder of a value that is not found yet.
pub const NONE: u32 = 0xffff_fff0;

/// The oracle's own hooks (R&C2 values in rc2::ADDRS).
pub const ADDRS: crate::ver::Addrs = crate::ver::Addrs { vblank_wait: 0x11f390, poll_head: NONE, pad_read: NONE, sif_call_rpc: 0x122810, sif_bind_rpc: 0x122630 };

/// The level the game is in and the loader's destination level word (R&C2 0x1a7a78 / 0x1b1680). [C] LEVEL is the index the
/// level record reader 0x13d310 gets (0x3a7e2c) and the level switcher 0x3bd3e8 writes (0x3bd6f4) from [0x1d9d04] (0x3bd6b8),
/// so that word is the destination [I: same role as R&C2's, no R&C2 twin matched].
pub const LEVEL: u32 = 0x1d545c;
pub const NEXT_LEVEL: u32 = 0x1d9d04;

/// libmc end callbacks and pointers (R&C2 values in rc2::MC).
pub const MC: crate::mc::McAddrs = crate::mc::McAddrs {
    cb_getinfo: 0x12e3a8,
    getinfo_ptrs: [(0x15a428, 0), (0x15a42c, 4), (0x15a430, 0x90)],
    cb_chdir: NONE,
    chdir_dir: 0x0010_0000,
    cb_read: 0x12dfa0,
    send_30: 0x15a480,
    send_414: 0x15a4b0,
};

/// libcdvd N-command client and the words its end callback leaves; 989snd's CD channel busy word (R&C2 values in rc2::CD_PAL).
pub const CD: crate::rc2::CdWords = crate::rc2::CdWords { ncmd_client: 0x140ad0, cmd: 0x13f960, busy: 0x13f934, result: 0x13f964, snd_cd_busy: 0x1d4980 };

/// Stub rules (oracle/stubs.txt format) and cold-boot hook rules (cold_hooks.txt format).
pub const STUBS: &str = include_str!("stubs.txt");
pub const HOOKS: &str = include_str!("cold_hooks.txt");

/// libmc's end callback of the calls with nothing to copy back (open, close, getdir, ...; 8 call sites 0x12dd60..0x12e948):
/// `j SignalSema([0x141540])` [C]. The other two are `MC.cb_getinfo` and `MC.cb_read`; this libmc has no chdir callback.
pub const MC_CB_DONE: u32 = 0x12dc88;

pub mod pad;
pub mod movie;
