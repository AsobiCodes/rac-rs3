//! Recording stand-ins of the voice layer and the LFO for tests and tools: RecVoices (logs the SPU2-facing events) and
//! NullLfo. Child module of `handler.rs`.

use super::*;

/// What [`RecVoices`] logs: the SPU2-facing events of the voice layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceEvent {
    /// Handler-time key-on request (the SPU2 sees it at `KeyOnsApplied`).
    KeyOn { voice: usize, slot: usize, sound: usize, grain: usize, tone_volume: i8, tone_pan: i16, volume: i16, pan: i16, priority: i8 },
    KeyOff { mask: VoiceMask, notify: bool },
    Kill { mask: VoiceMask, notify: bool },
    Pause { mask: VoiceMask },
    Resume { mask: VoiceMask },
    Volume { voice: usize, volume: i16, pan: i16, paused: bool },
    Pitch { voice: usize, bend: i16, pitch_mod: i16, paused: bool },
    KeyOffsApplied,
    KeyOnsApplied,
    Ended { voice: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Vs {
    Free,
    Keyed(u32),
    Releasing(u32),
}

/// Minimal voice pool for tests: first free voice, no steal, optional one-shot length and release time.
pub struct RecVoices {
    pub log: Vec<(u32, VoiceEvent)>,
    pub now: u32,
    /// Ticks until a keyed voice ends by itself (a one-shot sample); None = loops forever.
    pub natural_end: Option<u32>,
    /// Ticks from the applied KOFF to the voice being free again.
    pub release_ticks: u32,
    owner: [Option<usize>; VOICES],
    state: [Vs; VOICES],
    pending_off: Vec<usize>,
    pub keyons: u32,
}

impl RecVoices {
    pub fn new() -> RecVoices {
        RecVoices { log: Vec::new(), now: 0, natural_end: None, release_ticks: 8, owner: [None; VOICES], state: [Vs::Free; VOICES], pending_off: Vec::new(), keyons: 0 }
    }
    pub fn busy(&self) -> usize {
        self.state.iter().filter(|s| **s != Vs::Free).count()
    }
    pub fn events(&self) -> impl Iterator<Item = &(u32, VoiceEvent)> {
        self.log.iter()
    }
    fn push(&mut self, e: VoiceEvent) {
        self.log.push((self.now, e));
    }
    fn detach(&mut self, mask: VoiceMask, notify: bool, kill: bool) -> Vec<VoiceEnd> {
        let mut ends = Vec::new();
        for v in mask_voices(&mask) {
            if let Vs::Keyed(_) = self.state[v] {
                if let Some(slot) = self.owner[v].take() {
                    if notify {
                        ends.push(VoiceEnd { voice: v, slot });
                    }
                }
                if kill {
                    self.state[v] = Vs::Free;
                } else {
                    self.pending_off.push(v);
                }
            }
        }
        ends
    }
}

impl Default for RecVoices {
    fn default() -> Self {
        RecVoices::new()
    }
}

impl Voices for RecVoices {
    fn tick_begin(&mut self, tick: u32) {
        self.now = tick;
    }
    fn alloc(&mut self, tick: u32, _group: i8, _priority: i8) -> Option<Granted> {
        self.now = self.now.max(tick);
        let voice = (0..VOICES).find(|&i| self.state[i] == Vs::Free)?;
        self.state[voice] = Vs::Keyed(self.now);
        Some(Granted { voice, stolen: None })
    }
    fn key_on(&mut self, voice: usize, req: &KeyOn) {
        self.owner[voice] = Some(req.slot);
        self.keyons += 1;
        self.push(VoiceEvent::KeyOn {
            voice,
            slot: req.slot,
            sound: req.sound,
            grain: req.grain,
            tone_volume: req.tone_volume,
            tone_pan: req.tone_pan,
            volume: req.volume,
            pan: req.pan,
            priority: req.priority,
        });
    }
    fn key_off(&mut self, mask: VoiceMask, notify: bool) -> Vec<VoiceEnd> {
        self.push(VoiceEvent::KeyOff { mask, notify });
        self.detach(mask, notify, false)
    }
    fn kill(&mut self, mask: VoiceMask, notify: bool) -> Vec<VoiceEnd> {
        self.push(VoiceEvent::Kill { mask, notify });
        self.detach(mask, notify, true)
    }
    fn pause(&mut self, _slot: usize, mask: VoiceMask) {
        self.push(VoiceEvent::Pause { mask });
    }
    fn resume(&mut self, mask: VoiceMask) {
        self.push(VoiceEvent::Resume { mask });
    }
    fn revolume(&mut self, voice: usize, ctx: &VolCtx) {
        self.push(VoiceEvent::Volume { voice, volume: ctx.volume, pan: ctx.pan, paused: ctx.paused });
    }
    fn repitch(&mut self, voice: usize, ctx: &PitchCtx) {
        self.push(VoiceEvent::Pitch { voice, bend: ctx.bend, pitch_mod: ctx.pitch_mod, paused: ctx.paused });
    }
    fn apply_key_offs(&mut self, tick: u32) {
        if !self.pending_off.is_empty() {
            for v in std::mem::take(&mut self.pending_off) {
                if let Vs::Keyed(_) = self.state[v] {
                    self.state[v] = Vs::Releasing(tick + self.release_ticks);
                }
            }
            self.push(VoiceEvent::KeyOffsApplied);
        }
    }
    fn apply_key_ons(&mut self, _tick: u32) {
        if self.keyons > 0 {
            self.keyons = 0;
            self.push(VoiceEvent::KeyOnsApplied);
        }
    }
    fn poll_end(&mut self, tick: u32) -> Vec<VoiceEnd> {
        let mut ends = Vec::new();
        for v in 0..VOICES {
            match self.state[v] {
                Vs::Keyed(since) => {
                    if let Some(n) = self.natural_end {
                        if tick.saturating_sub(since) >= n {
                            self.state[v] = Vs::Free;
                            if let Some(slot) = self.owner[v].take() {
                                ends.push(VoiceEnd { voice: v, slot });
                            }
                            self.log.push((tick, VoiceEvent::Ended { voice: v }));
                        }
                    }
                }
                Vs::Releasing(until) => {
                    if tick >= until {
                        self.state[v] = Vs::Free;
                        self.log.push((tick, VoiceEvent::Ended { voice: v }));
                    }
                }
                Vs::Free => {}
            }
        }
        ends
    }
}

/// LFO stand-in: tracks the running list only, no update.
#[derive(Default)]
pub struct NullLfo {
    pub started: Vec<(usize, usize)>,
    pub stopped: Vec<(usize, usize)>,
    pub updates: u32,
}

impl Lfo for NullLfo {
    fn start(&mut self, core: &mut Core, handler: usize, index: usize) {
        core.slot_mut(handler).lfo[index].in_list = true;
        self.started.push((handler, index));
    }
    fn stop(&mut self, handler: usize, index: usize, slot: &mut LfoSlot) {
        if slot.in_list {
            self.stopped.push((handler, index));
        }
        slot.in_list = false;
    }
    fn update(&mut self, _core: &mut Core, _voices: &mut dyn Voices) {
        self.updates += 1;
    }
}
