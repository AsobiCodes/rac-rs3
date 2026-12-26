//! Stage 8: adopt a savestate's RUNNING 989snd driver. The retail module of a PCSX2 state sits at its own load address
//! (a second copy of the cosine table whose init flag [0x18e50] is 1 and whose tick counter [0x19770] runs; the copy the
//! earlier stages found at 0x99fa0 is the staged, never-run image). Everything below is read from that live module:
//! handler slots (64 x 0x114 at 0x1a2d0, list head 0x19750), voice records (48 x 0x38 at 0x1ff80, active list 0x19868),
//! masks, group ranges / volumes, the LFO list (0x18d60) and the R250 state. The SPU2 hardware side of every voice (envelope
//! phase / counter / level, sample position, registers) comes from `spu_voices.bin` (our own tool `spu_state`).
//! Layouts: our notes "Handler (running sound) struct", "Voice record".
use super::bank::Banks;
use super::driver::Inner;
use super::handler::{Handler, LfoSlot, SLOTS, VOICES};
use super::voices::{Reg, VState, VoiceRec};
use crate::spu2::{Cursor, Env, Phase, Spu2Voice};

pub const FLAG: usize = 0x18e50;
pub const LFO_HEAD: usize = 0x18d60;
pub const LIST_HEAD: usize = 0x19750;
pub const TICK: usize = 0x19770;
pub const RANGES: usize = 0x19848;
pub const ACTIVE: usize = 0x19868;
pub const GROUP_VOL: usize = 0x19870;
pub const OUT_MODE: usize = 0x198b0;
pub const REVERB: usize = 0x198d0;
pub const PENDING_KON: usize = 0x198d8;
pub const PENDING_KOFF: usize = 0x198e0;
pub const ON_MASK: usize = 0x198e8;
pub const OFF_MASK: usize = 0x198f0;
pub const SLOT_BASE: usize = 0x1a2d0;
pub const SLOT_SIZE: usize = 0x114;
pub const REC_BASE: usize = 0x1ff80;
pub const REC_SIZE: usize = 0x38;
pub const COUNTDOWN: usize = 0x1fb50;
const SINE: usize = 0x17d60;
pub const REV_MODE: usize = 0x196f0;
pub const REV_AREA: usize = 0x196f8;
pub const REV_FIXED: usize = 0x19700;
pub const REV_DEPTH_L: usize = 0x19708;
pub const REV_DEPTH_R: usize = 0x1970c;
pub const REV_CHAN: usize = 0x19710;
pub const REV_PENDING: usize = 0x19718;
pub const REV_SIZES: usize = 0x19720;
pub const REV_FADE_L: usize = 0x19a24;
pub const REV_FADE_R: usize = 0x19a40;

fn rd32(m: &[u8], a: usize) -> u32 {
    m.get(a..a + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
}
fn rd16(m: &[u8], a: usize) -> u16 {
    m.get(a..a + 2).map_or(0, |b| u16::from_le_bytes(b.try_into().unwrap()))
}
fn rd8(m: &[u8], a: usize) -> u8 {
    m.get(a).copied().unwrap_or(0)
}

/// Load address of the LIVE module: of the copies of the cosine table in the image, the one whose init flag is 1.
pub fn live_base(iop: &[u8]) -> Option<usize> {
    let cos: Vec<u8> = (0..64).flat_map(|i| (((0x7fff as f64) * (2.0 * std::f64::consts::PI * i as f64 / 2048.0).cos()) as i16).to_le_bytes()).collect();
    let (mut from, mut found) = (0, None);
    while let Some(p) = iop.get(from..).and_then(|r| r.windows(cos.len()).position(|w| w == &cos[..])) {
        let pos = from + p;
        if let Some(base) = pos.checked_sub(SINE) {
            if rd32(iop, base + FLAG) == 1 && base + REC_BASE + VOICES * REC_SIZE <= iop.len() {
                if found.is_some() {
                    return None;
                }
                found = Some(base);
            }
        }
        from = pos + 1;
    }
    found
}

/// One record of spu_voices.bin (our own tool `spu_state`; addresses in SPU2 halfwords).
#[derive(Clone, Copy, Debug, Default)]
pub struct SpuvRec {
    pub start: u32,
    pub next: u32,
    pub loop_start: u32,
    pub sp: u32,
    pub phase: u32,
    pub counter: u32,
    pub value: u32,
    pub endx: u32,
    pub voll: u16,
    pub volr: u16,
    pub pitch: u16,
    pub adsr1: u16,
    pub adsr2: u16,
    /// DecodeFifo write / read counters (running sample counts) and the sample the voice reads next (stage 8b).
    pub fifo_w: u32,
    pub fifo_r: u32,
    pub next_sample: i32,
    /// Stage 10a (version 3): the ADPCM history (V_Voice +8 / +0xc: after the whole NextA block once its first group was
    /// decoded), LoopFlags (+0x13) and the whole 32-entry DecodeFifo.
    pub prev1: i32,
    pub prev2: i32,
    pub flags: u8,
    pub fifo: [i32; 32],
}

/// Record size of spu_voices.bin version 3.
pub const SPUV_REC: usize = 200;

/// Sample position of the voice's NEXT READ as a running sample count (28 samples per block, absolute from address 0):
/// PCSX2 keeps no SCurrent in this build; NextA advances one halfword per decoded group of 4 samples (`NextA & 7` = 1 + groups
/// of the block decoded) and the decoder runs `DecPosWrite - DecPosRead` samples ahead of the voice's reads.
/// Returns (block halfword address, index inside the block).
pub fn play_position(next_a: u32, fifo_w: u32, fifo_r: u32) -> Option<(u32, u32)> {
    let ahead = fifo_w.checked_sub(fifo_r).filter(|&a| a <= 32)? as i64;
    let lin = (next_a >> 3) as i64 * 28 + 4 * ((next_a & 7) as i64 - 1).max(0);
    let lr = lin - ahead;
    (lr >= 0).then(|| (((lr / 28) * 8) as u32, (lr % 28) as u32))
}

/// The decode-ahead cursor of a running voice from its spu_voices.bin record (stage 10a). `block` / `loop_start` = NextA's block
/// and LoopStartA as offsets into `data` (the bank's sample data). SBuffer (NextA's block decoded) is rebuilt when groups of
/// it were already decoded (NextA & 7 > 1): k = 4 * (group - 1) of its samples are the newest FIFO entries, so the history
/// before the block is the two FIFO entries before them (or 0, 0 for the first block after KON); the rebuild is checked
/// against those k samples and against the dumped Prev1/Prev2 (the history after the block). Returns a note on a mismatch
/// (the dumped history is kept then).
pub fn adopt_cursor(sv: &SpuvRec, block: u32, loop_start: u32, data: &[u8]) -> (Cursor, Option<String>) {
    let group = sv.next & 7;
    let mut c = Cursor {
        block,
        group,
        loop_start,
        flags: sv.flags,
        frac: sv.sp & 0xfff,
        w: sv.fifo_w,
        r: sv.fifo_r,
        fifo: sv.fifo.map(|s| s as i16),
        prev1: sv.prev1,
        prev2: sv.prev2,
        sbuf: None,
        endx: sv.endx != 0,
    };
    if group <= 1 {
        return (c, None);
    }
    let k = 4 * (group - 1);
    let at = |n: u32| c.fifo[(c.w.wrapping_sub(n) & 31) as usize] as i32;
    let (mut h1, mut h2) = if c.w >= k + 2 { (at(k + 1), at(k + 2)) } else { (0, 0) };
    let Some(blk) = data.get(block as usize..block as usize + 16) else { return (c, Some("NextA block outside the sample data".into())) };
    let buf = super::super::spu2::decode_block(blk, &mut h1, &mut h2);
    let head_ok = (0..k).all(|n| buf[n as usize] as i32 == at(k - n));
    c.sbuf = Some(buf);
    if !head_ok || (h1, h2) != (sv.prev1, sv.prev2) {
        return (c, Some(format!("SBuffer rebuild differs (head {head_ok}, history {:?} vs dumped {:?})", (h1, h2), (sv.prev1, sv.prev2))));
    }
    (c, None)
}

pub fn parse_spuv(b: &[u8]) -> Option<Vec<SpuvRec>> {
    if b.len() < 8 + 48 * SPUV_REC || &b[..4] != b"SPUV" || rd32(b, 4) != 3 {
        return None;
    }
    Some(
        (0..VOICES)
            .map(|v| {
                let o = 8 + v * SPUV_REC;
                SpuvRec { start: rd32(b, o), next: rd32(b, o + 4), loop_start: rd32(b, o + 8), sp: rd32(b, o + 12), phase: rd32(b, o + 16), counter: rd32(b, o + 20), value: rd32(b, o + 24), endx: rd32(b, o + 28), voll: rd16(b, o + 32), volr: rd16(b, o + 34), pitch: rd16(b, o + 36), adsr1: rd16(b, o + 38), adsr2: rd16(b, o + 40), fifo_w: rd32(b, o + 48), fifo_r: rd32(b, o + 52), next_sample: rd32(b, o + 56) as i32, prev1: rd32(b, o + 60) as i32, prev2: rd32(b, o + 64) as i32, flags: b[o + 71], fifo: std::array::from_fn(|k| rd32(b, o + 72 + 4 * k) as i32) }
            })
            .collect(),
    )
}

/// IOP pointer -> handler slot.
fn slot_of(base: usize, p: u32) -> Option<usize> {
    let off = (p as usize).checked_sub(base + SLOT_BASE)?;
    (off % SLOT_SIZE == 0 && off / SLOT_SIZE < SLOTS).then_some(off / SLOT_SIZE)
}

fn read_handler(iop: &[u8], banks: &Banks, base: usize, i: usize, notes: &mut Vec<String>) -> Handler {
    let p = base + SLOT_BASE + i * SLOT_SIZE;
    let mut h = Handler { word: rd32(iop, p), ..Handler::default() };
    let sb = rd32(iop, p + 4);
    if sb == 0 {
        return h; // free slot: only the serial word survives
    }
    let bh = rd32(iop, p + 0x50);
    let Some(bank) = banks.get(bh) else {
        notes.push(format!("handler slot {i}: bank {bh:#x} is not loaded: slot left free"));
        return h;
    };
    let table = rd32(iop, bh as usize + 0x1c);
    let sound = (sb.wrapping_sub(table) / 12) as usize;
    if sb < table || (sb - table) % 12 != 0 || sound >= bank.sounds.len() {
        notes.push(format!("handler slot {i}: sound block {sb:#x} is not in bank {bh:#x}: slot left free"));
        return h;
    }
    if rd32(iop, p + 8) != 0 || rd32(iop, p + 0x24) != 0 || rd32(iop, p + 0x28) != 0 {
        notes.push(format!("handler slot {i}: fade / parent / child links set (not modelled)"));
    }
    h.bank = Some(bank.clone());
    h.bank_handle = bh;
    h.sound = sound;
    h.base_volume = rd16(iop, p + 0xc) as i16;
    h.pan_arg = rd16(iop, p + 0xe);
    h.volume = rd16(iop, p + 0x10) as i16;
    h.pan = rd16(iop, p + 0x12) as i16;
    h.pitch_mod = rd16(iop, p + 0x14) as i16;
    h.flags = rd8(iop, p + 0x16);
    h.group = rd8(iop, p + 0x17) as i8;
    h.masks = [rd32(iop, p + 0x18), rd32(iop, p + 0x1c)];
    h.centre = rd8(iop, p + 0x2c) as i8;
    h.centre_fine = rd8(iop, p + 0x2d) as i8;
    let s = |o: usize| rd16(iop, p + o) as i16;
    (h.bend, h.vol_off, h.scale, h.pan_off, h.pan_base, h.bend_off, h.bend_base, h.pmod_off, h.pmod_base, h.wait, h.idx) = (s(0x2e), s(0x30), s(0x32), s(0x34), s(0x36), s(0x38), s(0x3a), s(0x3c), s(0x3e), s(0x40), s(0x42));
    h.regs = [rd8(iop, p + 0x44) as i8, rd8(iop, p + 0x45) as i8, rd8(iop, p + 0x46) as i8, rd8(iop, p + 0x47) as i8];
    h.block_active = rd8(iop, p + 0x48) != 0;
    h.block_count = rd16(iop, p + 0x4a);
    h.block_skip = s(0x4c);
    for k in 0..4 {
        let q = p + 0x54 + 0x30 * k;
        h.lfo[k] = LfoSlot {
            wave: rd16(iop, q),
            target: rd8(iop, q + 2),
            link: rd8(iop, q + 3),
            flags: rd8(iop, q + 4),
            in_list: rd8(iop, q + 5) & 1 != 0,
            depth: rd16(iop, q + 6),
            depth_wide: rd32(iop, q + 8),
            phase: rd32(iop, q + 0xc),
            rate: rd32(iop, q + 0x10),
            rate_base: rd32(iop, q + 0x14),
            aux: rd32(iop, q + 0x18),
            state_1c: rd32(iop, q + 0x1c),
            amp: rd32(iop, q + 0x20) as i32,
            state_24: rd32(iop, q + 0x24),
        };
    }
    h
}

/// PCSX2 ADSR phase (0 stopped, 1 attack .. 4 release) -> the model's.
fn phase_of(p: u32) -> Phase {
    match p {
        1 => Phase::Attack,
        2 => Phase::Decay,
        3 => Phase::Sustain,
        4 => Phase::Release,
        _ => Phase::Stopped,
    }
}

impl Inner {
    /// The reverb variables of the live module (see `reverb.rs` for the layout): mode, block, fixed block, depth, work-area
    /// clear, fades. The SPU2 allocator is re-cut so it holds exactly the live blocks, and the core image gets EVOL / EFFECT_ENABLE
    /// the way the driver's own sequence leaves them (`Reverb::snapshot`).
    pub(crate) fn adopt_reverb(&mut self, iop: &[u8], base: usize) {
        use super::reverb::{Fade, Reverb, SIZES};
        let mut r = Reverb::new();
        let table: Vec<u32> = (0..10).map(|k| rd32(iop, base + REV_SIZES + 4 * k)).collect();
        if table == SIZES {
            r.sizes = SIZES;
        } else {
            self.notes.push(format!("reverb size table {table:x?} differs from the libsd preset sizes: using the live one"));
            r.sizes.copy_from_slice(&table);
        }
        for c in 0..2 {
            r.mode[c] = rd32(iop, base + REV_MODE + 4 * c) as i32;
            r.area[c] = rd32(iop, base + REV_AREA + 4 * c);
            r.fixed[c] = rd32(iop, base + REV_FIXED + 4 * c) as i32;
            r.depth[c] = [rd16(iop, base + REV_DEPTH_L + 2 * c), rd16(iop, base + REV_DEPTH_R + 2 * c)];
            r.chan[c] = rd32(iop, base + REV_CHAN + 4 * c);
            r.pending[c] = rd32(iop, base + REV_PENDING + 4 * c);
            for (s, o) in [REV_FADE_L, REV_FADE_R].into_iter().enumerate() {
                r.fade[c][s] = Fade { step: rd16(iop, base + o + 56 * c) as i16, target: rd16(iop, base + o + 4 + 56 * c) as i16 };
            }
        }
        // the allocator holds the boot's blocks (`boot` reserved the fixed block): swap them for the live ones
        for c in 0..2 {
            if let Some((a, n)) = self.rev.owned(c) {
                self.spu_mem.release(a, n);
            }
        }
        for c in 0..2 {
            if let Some((a, n)) = r.owned(c) {
                if !self.spu_mem.carve(a, n) {
                    self.notes.push(format!("reverb block of core {c} ({a:#x}, {n:#x}) is not free in the SPU2 allocator"));
                }
            }
        }
        self.rev = r;
        for o in self.rev.snapshot() {
            match o.reg {
                Reg::EvolL => self.core.core[o.index as usize].evol[0] = o.value as u16,
                Reg::EvolR => self.core.core[o.index as usize].evol[1] = o.value as u16,
                Reg::FxOn => self.core.core[o.index as usize].effect_enable = o.value != 0,
                _ => {}
            }
        }
    }

    /// Adopt the live driver of `iop` (see the module doc). Returns false when the image holds no running driver.
    ///
    /// Rule (stage 8c): the driver is adopted only with the SPU2 voice state of the save (`spuv`, our own tool spu_voices.bin).
    /// Without it the keyed voices would have to be invented (volume, loop position: no source), and the 4-poll countdown ends
    /// them at once; so a state without SPU2 hardware state keeps the stage 7d behaviour (banks and streams only, no handlers,
    /// no voices). Only old dev savestates lack it; the shipped game boots cold.
    pub fn adopt_driver(&mut self, iop: &[u8], vb: u32, spuv: Option<&[SpuvRec]>) -> bool {
        if spuv.is_none() || std::env::var("ORACLE_NOADOPT_DRIVER").is_ok() {
            return false; // no SPU2 state (see above); the env switch is the A/B switch for the gate (stage 8b): run as stage 7d did
        }
        let Some(base) = live_base(iop) else { return false };
        let tick = rd32(iop, base + TICK);
        self.drv.core.tick = tick;
        self.drv.voices.tick = tick;
        self.tick_off = tick.wrapping_sub(super::driver::tick_of(vb));
        if let Ok(r) = super::rng::Rng250::from_iop(iop, base as u32) {
            self.drv.core.rng = r;
        }
        self.adopt_reverb(iop, base);
        // handlers
        let mut notes = Vec::new();
        for i in 0..SLOTS {
            let h = read_handler(iop, &self.banks, base, i, &mut notes);
            self.drv.core.adopt_slot(i, h);
        }
        let (mut order, mut p, mut n) = (Vec::new(), rd32(iop, base + LIST_HEAD), 0);
        while p != 0 && n < 4 * SLOTS {
            if let Some(s) = slot_of(base, p) {
                if self.drv.core.slot(s).in_use() {
                    order.push(s);
                }
            }
            p = rd32(iop, p as usize + 0x20);
            n += 1;
        }
        self.drv.core.adopt_list(&order);
        // pool configuration
        let vo = &mut self.drv.voices;
        for g in 0..8 {
            vo.ranges[g] = (rd16(iop, base + RANGES + 4 * g) as i16, rd16(iop, base + RANGES + 4 * g + 2) as i16);
        }
        for g in 0..9 {
            vo.group_vol[g] = rd32(iop, base + GROUP_VOL + 4 * g) as i32;
        }
        vo.out_mode = rd16(iop, base + OUT_MODE) as i16;
        let m = |o: usize| [rd32(iop, base + o), rd32(iop, base + o + 4)];
        (vo.reverb, vo.pending_kon, vo.pending_koff, vo.on_mask, vo.off_mask) = (m(REVERB), m(PENDING_KON), m(PENDING_KOFF), m(ON_MASK), m(OFF_MASK));
        // voices (the SPU2 state of the save: `spuv`)
        for v in 0..VOICES {
            let r = base + REC_BASE + v * REC_SIZE;
            let state = match rd32(iop, r + 8) {
                1 => VState::Keyed,
                2 => VState::Claimed,
                3 => VState::Reserved,
                _ => VState::Free, // 0 free; 4 = stream voice: the stream engine allocates its own
            };
            if state == VState::Free {
                continue;
            }
            let owner = slot_of(base, rd32(iop, r + 0xc));
            let mut rec = VoiceRec { state, owner, callback: rd32(iop, r + 0x10) != 0, ..VoiceRec::default() };
            let mut bank = None;
            if let Some(o) = owner {
                let h = self.drv.core.slot(o);
                if let Some(b) = &h.bank {
                    let sb = rd32(iop, base + SLOT_BASE + o * SLOT_SIZE + 4);
                    let gt = rd32(iop, sb as usize + 8);
                    let tp = rd32(iop, r + 0x14);
                    let g = (tp.wrapping_sub(8).wrapping_sub(gt) / 0x28) as usize;
                    rec.tone = b.sounds[h.sound].grains.get(g).and_then(|g| g.tone());
                    if rec.tone.is_none() {
                        notes.push(format!("voice {v}: tone {tp:#x} is not a tone grain of its owner's sound"));
                    }
                    bank = Some((h.bank_handle, b.clone()));
                }
            }
            rec.centre = rd8(iop, r + 0x18) as i8;
            rec.centre_fine = rd8(iop, r + 0x19) as i8;
            rec.priority = rd8(iop, r + 0x1a);
            rec.group = rd8(iop, r + 0x1b) as i8;
            rec.stamp = rd32(iop, r + 0x1c);
            (rec.l, rec.r, rec.bend, rec.pmod) = (rd16(iop, r + 0x20) as i16, rd16(iop, r + 0x22) as i16, rd16(iop, r + 0x24) as i16, rd16(iop, r + 0x26) as i16);
            rec.tone_volume = rd8(iop, r + 0x2c) as i8;
            rec.tone_pan = rd16(iop, r + 0x2e) as i16;
            rec.countdown = rd8(iop, base + COUNTDOWN + v) as i8;
            let mut spu = Spu2Voice::default();
            if let (Some(sv), Some((bh, _))) = (spuv.and_then(|s| s.get(v)), bank.as_ref()) {
                if let Some(&(addr, len)) = self.bank_mem.get(bh) {
                    let off = |hw: u32| (hw as i64) * 2 - addr as i64;
                    // the decoder state as the SPU2 holds it (stage 10a): NextA, the FIFO and its counters, the history
                    let (ssa, blk, lp) = (off(sv.start), off(sv.next & !7), off(sv.loop_start));
                    let ok = |x: i64| x >= 0 && x < len as i64;
                    let fifo_ok = sv.fifo_w.wrapping_sub(sv.fifo_r) <= 32 && (1..8).contains(&(sv.next & 7));
                    if phase_of(sv.phase) != Phase::Stopped && ok(ssa) && ok(blk) && fifo_ok {
                        spu.env = Env::from_state(sv.adsr1, sv.adsr2, phase_of(sv.phase), sv.counter, sv.value as i32);
                        let data = bank.as_ref().map(|(_, b)| &b.data[..]).unwrap_or(&[]);
                        let (cur, note) = adopt_cursor(sv, blk as u32, if ok(lp) { lp as u32 } else { ssa as u32 }, data);
                        if let Some(n) = note {
                            notes.push(format!("voice {v}: {n}"));
                        }
                        spu.cur = cur;
                        spu.ssa = ssa as u32;
                    } else if phase_of(sv.phase) != Phase::Stopped {
                        notes.push(format!("voice {v}: SPU2 voice (StartA {:#x}) is outside its bank's sample data: hardware state not adopted", sv.start));
                    }
                    (spu.vol_l, spu.vol_r, spu.pitch, spu.adsr1, spu.adsr2) = (sv.voll, sv.volr, sv.pitch, sv.adsr1, sv.adsr2);
                }
            }
            spu.reverb = vo.reverb[v / 24] & (1 << (v % 24)) != 0;
            vo.adopt_voice(v, rec, spu, bank);
        }
        // the active list in link order; the VMIX registers hold the dry bit of every keyed voice
        vo.active.clear();
        let (mut p, mut n) = (rd32(iop, base + ACTIVE) as usize, 0);
        while p >= base + REC_BASE && p < base + REC_BASE + VOICES * REC_SIZE && n < VOICES {
            let v = (p - base - REC_BASE) / REC_SIZE;
            if vo.rec[v].state == VState::Keyed {
                vo.active.push(v);
                vo.vmix_l[v / 24] |= 1 << (v % 24);
                vo.vmix_r[v / 24] |= 1 << (v % 24);
            }
            p = rd32(iop, p) as usize;
            n += 1;
        }
        // LFO running list
        let (mut list, mut q, mut n) = (Vec::new(), rd32(iop, base + LFO_HEAD), 0);
        while q != 0 && n < 16 {
            let off = (q as usize).wrapping_sub(base + SLOT_BASE);
            if off / SLOT_SIZE < SLOTS && off % SLOT_SIZE >= 0x54 && (off % SLOT_SIZE - 0x54) % 0x30 == 0 {
                list.push((off / SLOT_SIZE, (off % SLOT_SIZE - 0x54) / 0x30));
            }
            q = rd32(iop, q as usize + 0x2c);
            n += 1;
        }
        self.drv.lfo.list = list;
        self.notes.extend(notes);
        true
    }
}
