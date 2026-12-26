//! Version-3 ('SBlk' 3, R&C3) rules of the grain interpreter, on top of the version-1 model in `handler.rs` (child module,
//! so it reaches the handler internals). Source: our notes (989snd of SCES-52456): module-wide global registers
//! (32 bytes at 0x1d618, accessors 0x45c0 / 0x45ec), negative register indexes = globals, type 44 copy register,
//! type 22 loop guard (handler flag 0x40), type 26 with a u24 operand, tone volume / pan -5 random and <= -6 global.

use super::*;

/// Handler flag +0x16 bit 0x40: the loop-end guard (type 22), cleared at play setup / every tick / the stop section.
const LOOP_GUARD: u8 = 0x40;
/// Global registers (module 0x1d618, 0x20 bytes).
pub const GLOBALS: usize = 32;
/// Bit 31 of the saved picks count: the 32 global bytes follow the picks (old snapshots never set it).
const GLOBALS_BIT: u32 = 0x8000_0000;

impl Core {
    /// Global register `n`, 1-based as the EE commands and the retail accessor 0x45c0 number them (out of range: 0).
    pub fn global(&self, n: i32) -> i8 {
        usize::try_from(n - 1).ok().and_then(|i| self.globals.get(i)).copied().unwrap_or(0)
    }
    /// 0x45ec: set global register `n` (1-based; out of range ignored).
    pub fn set_global(&mut self, n: i32, v: i8) {
        if let Some(g) = usize::try_from(n - 1).ok().and_then(|i| self.globals.get_mut(i)) {
            *g = v;
        }
    }

    /// Does slot `s` play a version-3 sound (its first grain carries the v3 tag)?
    pub(super) fn slot_v3(&self, s: usize) -> bool {
        let h = &self.slots[s];
        h.bank.as_ref().and_then(|b| b.sounds.get(h.sound)).and_then(|sd| sd.grains.first()).is_some_and(Grain::v3)
    }

    /// A negative register index of a v3 sound addresses globals[!i] (out of range: 0).
    pub(super) fn global_by_index(&self, i: i16) -> i8 {
        self.globals.get((!i) as usize).copied().unwrap_or(0)
    }
    pub(super) fn set_global_by_index(&mut self, i: i16, v: i8) {
        if let Some(g) = self.globals.get_mut((!i) as usize) {
            *g = v;
        }
    }

    /// v3 overrides of `exec`: 22 (guard), 26 (u24 operand), 44 (copy register). None = the v1 rule applies.
    pub(super) fn exec_v3(&mut self, s: usize, grains: &[Grain], gi: usize) -> Option<i32> {
        let g = &grains[gi];
        match g.kind {
            44 => {
                // bank3 maps b0 / b1 to s16 p0 / p2
                let x = self.reg(s, g.s16_at(0));
                self.set_reg(s, g.s16_at(2), x);
                Some(0)
            }
            26 => Some((self.rng.next() as u32 % g.u32_at(0).wrapping_add(1).max(1)) as i32),
            22 => {
                // 0x506c: idx := (nearest type-21 before this grain) - 1; the first loop-back in a tick sets the guard
                // and costs nothing, a later one (guard still set) costs one extra tick.
                let mut j = self.slots[s].idx as i32 - 1;
                while j >= 0 {
                    if grains[j as usize].kind == 21 {
                        let h = &mut self.slots[s];
                        h.idx = (j - 1) as i16;
                        if h.flags & LOOP_GUARD != 0 {
                            return Some(1);
                        }
                        h.flags |= LOOP_GUARD;
                        return Some(0);
                    }
                    j -= 1;
                }
                self.error(s, err::LOOP_END_WITHOUT_START);
                Some(-1)
            }
            _ => None,
        }
    }

    /// Tone volume byte of a v3 tone: -1..-4 register, -5 random & 0x7f, <= -6 global[-v - 6].
    pub(super) fn tone_volume_v3(&mut self, s: usize, vol: i8) -> i8 {
        match vol {
            -4..=-1 => self.reg(s, !(vol as i16)),
            -5 => (self.rng.next() & 0x7f) as u8 as i8,
            _ => self.globals.get((-(vol as i32) - 6) as usize).copied().unwrap_or(0),
        }
    }
    /// Tone pan of a v3 tone: -1..-4 register * 360 / 127, -5 random % 360, <= -6 global * 360 / 127.
    pub(super) fn tone_pan_v3(&mut self, s: usize, pan: i16) -> i16 {
        match pan {
            -4..=-1 => ((self.reg(s, !pan) as i32 * 0x168) / 0x7f) as i16,
            -5 => (self.rng.next() as i32 % 0x168) as i16,
            _ => {
                let g = self.globals.get((-(pan as i32) - 6) as usize).copied().unwrap_or(0);
                ((g as i32 * 0x168) / 0x7f) as i16
            }
        }
    }

    /// 0x47d0 / 0x4918 / 0x4260: clear the loop guard of a v3 handler.
    pub(super) fn clear_loop_guard(&mut self, s: usize) {
        if self.slot_v3(s) {
            self.slots[s].flags &= !LOOP_GUARD;
        }
    }

    /// Picks count word for a snapshot: bit 31 = the global bytes follow the picks.
    pub(super) fn picks_word(&self) -> u32 {
        self.picks.len() as u32 | if self.globals.iter().any(|&g| g != 0) { GLOBALS_BIT } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snd989::bank::{Signature, Sound};

    fn gr(kind: u32, delay: u16, f: impl FnOnce(&mut [u8; 32])) -> Grain {
        let mut p = [0u8; 32];
        f(&mut p);
        p[28..32].copy_from_slice(&crate::snd989::bank3::V3_TAG);
        Grain { kind, delay, p }
    }
    fn w16(p: &mut [u8; 32], o: usize, v: i16) {
        p[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn tone(vol: i8, pan: i16) -> Grain {
        gr(1, 0, |p| {
            p[1] = vol as u8;
            w16(p, 4, pan);
        })
    }
    /// v3 grain as bank3 maps it: p0 / p2 s16 (registers, copy), p2 byte value for 30, p0..3 u24 for 26.
    fn w3(kind: u32, delay: u16, b: [i8; 3]) -> Grain {
        gr(kind, delay, move |p| match kind {
            30 => {
                w16(p, 0, b[0] as i16);
                p[2] = b[1] as u8;
            }
            44 => {
                w16(p, 0, b[0] as i16);
                w16(p, 2, b[1] as i16);
            }
            _ => w16(p, 0, b[0] as i16),
        })
    }
    fn mk(grains: Vec<Grain>) -> Arc<Bank> {
        let s = Sound { volume: 100, group: 0, pan: 90, pad5: 0, flags: 0, grain_offset: 0, grains };
        Arc::new(Bank { signature: Signature { id: 0, sounds: 1, grains: 0, vags: 0 }, sounds: vec![s], data: vec![] })
    }
    fn rng() -> Rng250 {
        let mut t = [0u16; 250];
        for (i, x) in t.iter_mut().enumerate() {
            *x = (i as u16).wrapping_mul(40503).wrapping_add(7);
        }
        Rng250::from_state(t, 0).unwrap()
    }
    /// Grains as given (no v3 tag added).
    fn run_raw(grains: Vec<Grain>) -> (Core, usize, Vec<(i8, i16)>) {
        let mut c = Core::new(rng());
        let (mut v, mut l) = (RecVoices::new(), NullLfo::default());
        let h = c.play(&mut v, &mut l, 0, &mk(grains), 0, &A);
        assert_ne!(h, 0);
        (c, ((h >> 16) & 0xff) as usize, vec![])
    }
    const A: PlayArgs = PlayArgs { scale: 0x400, pan: -1, pitch_mod: 0, bend: 0, regs: None };
    fn run(grains: Vec<Grain>) -> (Core, usize, Vec<(i8, i16)>) {
        let mut c = Core::new(rng());
        let (mut v, mut l) = (RecVoices::new(), NullLfo::default());
        let h = c.play(&mut v, &mut l, 0, &mk(grains), 0, &A);
        assert_ne!(h, 0);
        let ks = v
            .log
            .iter()
            .filter_map(|(_, e)| if let VoiceEvent::KeyOn { tone_volume, tone_pan, .. } = e { Some((*tone_volume, *tone_pan)) } else { None })
            .collect();
        (c, ((h >> 16) & 0xff) as usize, ks)
    }

    #[test]
    fn global_accessors_are_one_based_and_range_checked() {
        let mut c = Core::new(rng());
        c.set_global(1, 5);
        c.set_global(32, -3);
        c.set_global(0, 9);
        c.set_global(33, 9);
        assert_eq!((c.global(1), c.global(32), c.global(0), c.global(33)), (5, -3, 0, 0));
        assert_eq!(c.globals[0], 5);
        assert_eq!(c.globals[31], -3);
    }

    #[test]
    fn negative_register_indexes_hit_globals_only_for_v3() {
        // g1 := 0x7f, g2 := 9, r1 := g1, inc g1 caps at 127
        let (c, s, _) = run(vec![w3(30, 0, [-1, 0x7f, 0]), w3(30, 0, [-2, 9, 0]), w3(44, 0, [-1, 1, 0]), w3(32, 0, [-1, 0, 0]), w3(41, 50, [0; 3])]);
        assert_eq!((c.global(1), c.global(2)), (127, 9));
        assert_eq!(c.slot(s).regs[1], 127);
        // out-of-range global index: reads 0, write ignored
        let (c, s, _) = run(vec![w3(30, 0, [-40, 5, 0]), w3(44, 0, [-40, 2, 0]), w3(41, 50, [0; 3])]);
        assert_eq!((c.slot(s).regs[2], c.globals.iter().all(|&g| g == 0)), (0, true));
        // a v1 grain (no tag): the negative register stays ignored
        let mut p = [0u8; 32];
        w16(&mut p, 0, -1);
        w16(&mut p, 2, 5);
        let (c, _, _) = run_raw(vec![Grain { kind: 30, delay: 0, p }, Grain { kind: 41, delay: 50, p: [0; 32] }]);
        assert_eq!(c.globals, [0; GLOBALS]);
    }

    #[test]
    fn type_44_copies_on_v3() {
        let (c, s, _) = run(vec![w3(30, 0, [2, 77, 0]), w3(44, 0, [2, 3, 0]), w3(41, 50, [0; 3])]);
        assert_eq!(c.slot(s).regs, [0, 0, 77, 77]);
    }

    #[test]
    fn type_44_on_a_v1_sound_is_a_bad_grain() {
        let mut c = Core::new(rng());
        let (mut v, mut l) = (RecVoices::new(), NullLfo::default());
        let b = mk(vec![Grain { kind: 44, delay: 0, p: [0; 32] }, Grain { kind: 41, delay: 50, p: [0; 32] }]);
        assert_eq!(c.play(&mut v, &mut l, 0, &b, 0, &A), 0, "BAD_GRAIN stops the sound");
        assert_eq!(c.errors.len(), 1);
    }

    #[test]
    fn type_26_uses_the_u24_operand() {
        // operand 0x10000 does not fit the v1 s16 slot: the wait must be one draw % 0x10001
        let g = gr(26, 0, |p| p[0..4].copy_from_slice(&0x01_0000u32.to_le_bytes()));
        let (c, s, _) = run(vec![g, gr(41, 0, |_| {}), gr(24, 0, |_| {})]);
        let want = (rng().next() as u32 % 0x10001) as i16;
        assert_eq!(c.slot(s).wait, want);
    }

    #[test]
    fn tone_volume_and_pan_registers_random_and_globals() {
        let mut c = Core::new(rng());
        c.set_global(1, 127);
        c.set_global(2, 64);
        let (mut v, mut l) = (RecVoices::new(), NullLfo::default());
        let b = mk(vec![w3(30, 0, [1, 100, 0]), tone(-2, -2), tone(-6, -6), tone(-7, -7), tone(-5, -5), gr(41, 50, |_| {})]);
        c.play(&mut v, &mut l, 0, &b, 0, &A);
        let ks: Vec<_> = v.log.iter().filter_map(|(_, e)| if let VoiceEvent::KeyOn { tone_volume, tone_pan, .. } = e { Some((*tone_volume, *tone_pan)) } else { None }).collect();
        assert_eq!(ks.len(), 4);
        assert_eq!(ks[0], (100, (100i32 * 0x168 / 0x7f) as i16), "-2 = r1");
        assert_eq!(ks[1], (127, 0x168), "-6 = global 1");
        assert_eq!(ks[2], (64, (64i32 * 0x168 / 0x7f) as i16), "-7 = global 2");
        assert!((0..=0x7f).contains(&(ks[3].0 as i32)) && (0..0x168).contains(&ks[3].1), "-5 = random");
    }

    #[test]
    fn loop_guard_costs_a_tick_on_the_second_loop_back_within_a_tick() {
        // r0 := 2; 21; inc r0... : loop end (22) runs twice in one tick when the body has no delay: 2nd costs 1 tick
        let g = vec![w3(21, 0, [0; 3]), w3(22, 0, [0; 3]), w3(22, 0, [0; 3]), gr(24, 0, |_| {})];
        let mut c = Core::new(rng());
        let (mut v, mut l) = (RecVoices::new(), NullLfo::default());
        let b = mk(g);
        let h = c.play(&mut v, &mut l, 0, &b, 0, &A);
        let s = ((h >> 16) & 0xff) as usize;
        // grain 1 (22): first loop-back sets the guard, idx -> 0 then +1 = grain 1 again: guard set -> returns 1
        assert_eq!(c.slot(s).wait, 1, "second loop-back in one tick waits one tick");
        assert_ne!(c.slot(s).flags & LOOP_GUARD, 0);
        c.iteration(&mut v, &mut l);
        assert_eq!(c.slot(s).wait, 1, "the tick clears the guard, the spin sets it again and waits again");
    }

    #[test]
    fn stop_section_clears_the_guard() {
        let mut c = Core::new(rng());
        let (mut v, mut l) = (RecVoices::new(), NullLfo::default());
        let b = mk(vec![tone(100, 0), gr(41, 500, |_| {})]);
        let h = c.play(&mut v, &mut l, 0, &b, 0, &A);
        let s = ((h >> 16) & 0xff) as usize;
        c.slots[s].flags |= LOOP_GUARD;
        c.clear_loop_guard(s);
        assert_eq!(c.slots[s].flags & LOOP_GUARD, 0);
    }

    #[test]
    fn snapshot_carries_globals_and_old_snapshots_still_load() {
        use crate::snd989::bank::Banks;
        use crate::snd989::persist::{In, Out};
        let mut c = Core::new(rng());
        let banks = Banks::default();
        let mut o = Out::new();
        c.save(&mut o);
        let old = o.0;
        let mut d = Core::new(rng());
        d.set_global(3, 1);
        d.load(&mut In::new(&old), &banks);
        assert_eq!(d.globals, [0; GLOBALS], "no globals bit: globals reset to 0");
        c.set_global(3, -7);
        c.set_global(32, 100);
        let mut o = Out::new();
        c.save(&mut o);
        let bytes = o.0;
        let mut d = Core::new(rng());
        let mut i = In::new(&bytes);
        d.load(&mut i, &banks);
        assert!(i.done());
        assert_eq!((d.global(3), d.global(32), d.global(1)), (-7, 100, 0));
    }

    /// Diagnostic on the real Veldin bank (env RC3_ISO): play the sounds the game asks for in Veldin and print what happens.
    #[test]
    #[ignore]
    fn rc3_veldin_plays() {
        use std::io::{Read, Seek, SeekFrom};
        let path = std::env::var("RC3_ISO").expect("set RC3_ISO");
        let mut f = std::fs::File::open(path).unwrap();
        f.seek(SeekFrom::Start(1_197_139 * 0x800)).unwrap();
        let mut c = vec![0u8; 787 * 0x800];
        f.read_exact(&mut c).unwrap();
        let b = Arc::new(Bank::parse(&c).unwrap());
        for &n in &[0xa1, 0x107, 0x108, 0xe8, 0xcc, 0xe9, 0xa0, 0x9d, 0x12, 0x14, 0xd4, 0x80] {
            let s = &b.sounds[n as usize];
            let kinds: Vec<String> = s.grains.iter().map(|g| format!("{}d{}:{:02x?}", g.kind, g.delay, &g.p[..12])).collect();
            for (name, r) in [("rng", rng()), ("zero", Rng250::from_state([0; 250], 0).unwrap())] {
                let mut core = Core::new(r);
                let (mut v, mut l) = (RecVoices::new(), NullLfo::default());
                let a = PlayArgs { scale: 0x400, pan: 0, pitch_mod: 0, bend: 0, regs: None };
                let h = core.play(&mut v, &mut l, 0x1a1e00, &b, n, &a);
                let keyons = v.events().filter(|e| matches!(e.1, VoiceEvent::KeyOn { .. })).count();
                eprintln!("snd {n:#x} {name} -> {h:#x} keyons {keyons}");
            }
            eprintln!("snd {n:#x} vol {} group {} flags {:#x} grains {}", s.volume, s.group, s.flags, kinds.join(" / "));
        }
    }
}
