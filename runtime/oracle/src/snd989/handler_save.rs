//! Savestate of the grain interpreter (oracle snapfile section): LfoSlot, Handler and Core save / load. Child module of
//! `handler.rs`.

use super::*;
use super::super::bank::Banks;
use super::super::persist::{In, Out};


impl LfoSlot {
    pub fn save(&self, o: &mut Out) {
        o.u16(self.wave);
        o.u8(self.target);
        o.u8(self.link);
        o.u8(self.flags);
        o.bool(self.in_list);
        o.u16(self.depth);
        o.u32(self.depth_wide);
        o.u32(self.phase);
        o.u32(self.rate);
        o.u32(self.rate_base);
        o.u32(self.aux);
        o.u32(self.state_1c);
        o.i32(self.amp);
        o.u32(self.state_24);
    }
    pub fn load(i: &mut In) -> LfoSlot {
        LfoSlot {
            wave: i.u16(),
            target: i.u8(),
            link: i.u8(),
            flags: i.u8(),
            in_list: i.bool(),
            depth: i.u16(),
            depth_wide: i.u32(),
            phase: i.u32(),
            rate: i.u32(),
            rate_base: i.u32(),
            aux: i.u32(),
            state_1c: i.u32(),
            amp: i.i32(),
            state_24: i.u32(),
        }
    }
}

impl Handler {
    pub fn save(&self, o: &mut Out) {
        o.u32(self.word);
        o.bool(self.bank.is_some());
        o.u32(self.bank_handle);
        o.len(self.sound);
        o.opt_usize(self.next);
        o.i16(self.base_volume);
        o.u16(self.pan_arg);
        o.i16(self.volume);
        o.i16(self.pan);
        o.i16(self.pitch_mod);
        o.u8(self.flags);
        o.i8(self.group);
        o.mask(&self.masks);
        o.i8(self.centre);
        o.i8(self.centre_fine);
        for v in [self.bend, self.vol_off, self.scale, self.pan_off, self.pan_base, self.bend_off, self.bend_base, self.pmod_off, self.pmod_base, self.wait, self.idx] {
            o.i16(v);
        }
        for r in self.regs {
            o.i8(r);
        }
        o.bool(self.block_active);
        o.u16(self.block_count);
        o.i16(self.block_skip);
        for l in &self.lfo {
            l.save(o);
        }
    }
    pub fn load(i: &mut In, banks: &Banks) -> Handler {
        let word = i.u32();
        let has_bank = i.bool();
        let bank_handle = i.u32();
        let bank = if has_bank { banks.get(bank_handle).cloned() } else { None }; // a bank freed while the handler still ran (a level change) loads as no bank
        let sound = i.len();
        let next = i.opt_usize();
        let (base_volume, pan_arg, volume, pan, pitch_mod) = (i.i16(), i.u16(), i.i16(), i.i16(), i.i16());
        let (flags, group, masks, centre, centre_fine) = (i.u8(), i.i8(), i.mask(), i.i8(), i.i8());
        let mut w = [0i16; 11];
        for x in &mut w {
            *x = i.i16();
        }
        let regs = [i.i8(), i.i8(), i.i8(), i.i8()];
        let (block_active, block_count, block_skip) = (i.bool(), i.u16(), i.i16());
        let lfo = std::array::from_fn(|_| LfoSlot::load(i));
        Handler {
            word,
            bank,
            bank_handle,
            sound,
            next,
            base_volume,
            pan_arg,
            volume,
            pan,
            pitch_mod,
            flags,
            group,
            masks,
            centre,
            centre_fine,
            bend: w[0],
            vol_off: w[1],
            scale: w[2],
            pan_off: w[3],
            pan_base: w[4],
            bend_off: w[5],
            bend_base: w[6],
            pmod_off: w[7],
            pmod_base: w[8],
            wait: w[9],
            idx: w[10],
            regs,
            block_active,
            block_count,
            block_skip,
            lfo,
        }
    }
}

impl Core {
    pub fn save(&self, o: &mut Out) {
        o.len(self.slots.len());
        for h in &self.slots {
            h.save(o);
        }
        o.opt_usize(self.head);
        o.opt_usize(self.tail);
        o.u32(self.tick);
        let (t, ix) = self.rng.state();
        for v in t {
            o.u16(*v);
        }
        o.len(ix);
        o.len(self.errors.len());
        for e in &self.errors {
            o.u32(e.tick);
            o.u32(e.code);
            o.len(e.slot);
            o.i16(e.idx);
        }
        let mut p: Vec<_> = self.picks.iter().collect();
        p.sort();
        o.u32(self.picks_word());
        for ((bh, snd, g), v) in p {
            o.u32(*bh);
            o.len(*snd);
            o.len(*g);
            o.i16(*v);
        }
        if self.picks_word() & 0x8000_0000 != 0 {
            for g in self.globals {
                o.i8(g);
            }
        }
    }
    pub fn load(&mut self, i: &mut In, banks: &Banks) {
        let n = i.len();
        self.slots = (0..n).map(|_| Handler::load(i, banks)).collect();
        self.head = i.opt_usize();
        self.tail = i.opt_usize();
        self.tick = i.u32();
        let mut t = [0u16; super::super::rng::LEN];
        for v in &mut t {
            *v = i.u16();
        }
        let ix = i.len();
        self.rng = Rng250::from_state(t, ix).expect("savestate: R250 index");
        let n = i.len();
        self.errors = (0..n).map(|_| SndError { tick: i.u32(), code: i.u32(), slot: i.len(), idx: i.i16() }).collect();
        let w = i.u32();
        self.picks = (0..(w & 0x7fff_ffff)).map(|_| ((i.u32(), i.len(), i.len()), i.i16())).collect();
        self.globals = [0; handler3::GLOBALS];
        if w & 0x8000_0000 != 0 {
            for g in &mut self.globals {
                *g = i.i8();
            }
        }
        // [b159 R4-2] (audit R4-11) A sound whose bank the game had unloaded comes back without a bank, so its slot counts as free
        // while it is still in the list: the next sound in that slot would cut off every sound behind it. It leaves the list.
        for s in 0..self.slots.len() {
            if self.slots[s].bank.is_none() && self.slots[s].word & super::HANDLE_LINKED != 0 {
                self.free(s);
            }
        }
    }
}
