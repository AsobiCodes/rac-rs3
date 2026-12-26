//! 'SBlk' version 3 (R&C3 PAL SCES-52456): parse into the version-1 model (`Bank` / `Sound` / `Grain`). Format and
//! operand table: our notes (this folder). A v3 grain is 8 bytes {u32 type << 24 | operand, u32 delay}; tone (1, 9),
//! LFO (4) and types 7 / 8 point with their operand into the grain data area (SBlk +0x34) at a record whose bytes have
//! the version-1 operand layout; every other type keeps its operands in the word (b0, b1, b2 = word bytes 0..2, read as
//! s8). Each operand is placed where the version-1 handler reads it (s16 slots sign-extended, so a negative register
//! index stays negative = a global register, see `handler.rs`).
//!
//! The model has no bank version field (other crates build `Bank` literals): a v3 grain carries `V3_TAG` in p[28..32],
//! bytes no version-1 handler reads. `Grain::v3` selects the version-3 rules in the handler (global registers, type 44,
//! the type-22 loop guard, the u24 random wait, tone volume / pan -5 / <= -6). The tag survives `Bank::save` / `load`.

use super::bank::{Bank, Grain, Signature, Sound, SOUND_BYTES};

/// Marker of a version-3 grain in p[28..32].
pub const V3_TAG: [u8; 4] = *b"SBv3";
/// Bytes of a data-area record copied into p (the rest of p up to the tag stays zero).
const RECORD_BYTES: usize = 28;
/// SBlk +0x34: byte offset of the grain data area inside the SBlk block.
const DATA_AREA: usize = 0x34;

impl Grain {
    /// A grain of a version-3 bank (`V3_TAG`).
    pub fn v3(&self) -> bool {
        self.p[28..32] == V3_TAG
    }
}

fn u32le(b: &[u8], o: usize) -> Result<u32, String> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(|| format!("bank v3: read at {o:#x} outside the data"))
}

fn put16(p: &mut [u8; 32], at: usize, v: i16) {
    p[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

/// One v3 grain word -> (model kind, p). `meta` = the SBlk block, `area` = its data-area offset.
pub fn grain_v3(meta: &[u8], area: usize, word: u32) -> Result<(u32, [u8; 32]), String> {
    let kind = word >> 24;
    let op = word & 0x00ff_ffff;
    let b = [word as u8 as i8 as i16, (word >> 8) as u8 as i8 as i16, (word >> 16) as u8 as i8 as i16];
    let mut p = [0u8; 32];
    let kind = match kind {
        1 | 9 | 4 | 7 | 8 => {
            let at = area.checked_add(op as usize).filter(|&a| a <= meta.len()).ok_or_else(|| format!("bank v3: type {kind} record {op:#x} outside the block"))?;
            let n = (meta.len() - at).min(RECORD_BYTES);
            p[..n].copy_from_slice(&meta[at..at + n]);
            if kind == 9 {
                1 // 0x1d638[9] = 0x4a2c, the tone handler
            } else {
                kind
            }
        }
        // u24 operand: rand % (op + 1) (`divu`); the handler reads u32_at(0) for v3
        26 => {
            p[..4].copy_from_slice(&op.to_le_bytes());
            kind
        }
        // b0
        27 | 28 | 29 | 32 | 33 | 35 | 36 => {
            put16(&mut p, 0, b[0]);
            kind
        }
        // 30: b0 reg, b1 u8 value (the handler reads p2 as u8)
        30 => {
            put16(&mut p, 0, b[0]);
            p[2] = word.to_le_bytes()[1];
            kind
        }
        // b0, b1
        37 | 40 | 44 => {
            put16(&mut p, 0, b[0]);
            put16(&mut p, 2, b[1]);
            kind
        }
        // b0, b1, b2
        25 | 31 | 34 | 39 => {
            put16(&mut p, 0, b[0]);
            put16(&mut p, 2, b[1]);
            put16(&mut p, 4, b[2]);
            kind
        }
        // no operands: 0 / 2 / 3 / 20..24 / 38 / 41..43; types 5 / 6 / 10..19 / >= 45 are not modelled (the handler
        // answers BAD_GRAIN and stops): their raw operand bytes are kept in p0..p2
        _ => {
            p[..3].copy_from_slice(&word.to_le_bytes()[..3]);
            kind
        }
    };
    p[28..32].copy_from_slice(&V3_TAG);
    Ok((kind, p))
}

/// Parse a version-3 'SBlk' block (`meta`) with its sample data chunk (`data`).
pub fn parse_v3(meta: &[u8], data: &[u8]) -> Result<Bank, String> {
    if meta.get(0..4) != Some(b"SBlk".as_slice()) || u32le(meta, 4)? != 3 {
        return Err("sound bank: not an SBlk version 3 block".into());
    }
    let signature = Signature::from_sblk(meta)?;
    let sound_table = u32le(meta, 0x1c)? as usize;
    let grain_table = u32le(meta, 0x20)? as usize;
    let area = u32le(meta, DATA_AREA)? as usize;
    let grains_end = grain_table + signature.grains as usize * 8;
    if grains_end > meta.len() || area > meta.len() {
        return Err(format!("bank v3: grain table {grain_table:#x} x{} / data area {area:#x} outside the block", signature.grains));
    }
    let mut sounds = Vec::with_capacity(signature.sounds as usize);
    for i in 0..signature.sounds as usize {
        let at = sound_table + i * SOUND_BYTES;
        let e = meta.get(at..at + SOUND_BYTES).ok_or_else(|| format!("bank v3: sound {i} entry outside the block"))?;
        let (count, grain_offset) = (e[4] as usize, u32le(e, 8)?);
        let mut list = Vec::with_capacity(count);
        for g in 0..count {
            let o = grain_table + grain_offset as usize + g * 8;
            if o + 8 > grains_end {
                return Err(format!("bank v3: sound {i} grain {g} outside the grain table"));
            }
            let (word, delay) = (u32le(meta, o)?, u32le(meta, o + 4)?);
            let (kind, p) = grain_v3(meta, area, word).map_err(|err| format!("sound {i} grain {g}: {err}"))?;
            // the model keeps the u16 the v1 driver reads; every v3 delay checked so far fits (test below)
            list.push(Grain { kind, delay: delay as u16, p });
        }
        sounds.push(Sound { volume: e[0] as i8, group: e[1], pan: u16::from_le_bytes([e[2], e[3]]), pad5: e[5], flags: u16::from_le_bytes([e[6], e[7]]), grain_offset, grains: list });
    }
    Ok(Bank { signature, sounds, data: data.to_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A v3 container: 2 sounds; sound 0 = tone (type 9) + LFO (4) + one word grain of each mapped kind; sound 1 = type 44.
    pub fn synthetic() -> Vec<u8> {
        let words: Vec<(u32, u32)> = vec![
            (9 << 24, 3),
            (4 << 24 | 0x18, 0),
            (25 << 24 | 0x00_02_03, 0),        // N 3, L 2, last 0
            (26 << 24 | 1500, 0),
            (27 << 24 | 0xf6, 0),              // -10 %
            (30 << 24 | 0x7f_ff, 0),           // reg -1 (global 0) := 0x7f
            (31 << 24 | 0x05_fb_01, 0),        // reg 1 in -5..5
            (34 << 24 | 0x02_01_00, 0),        // if r0 == 2
            (35 << 24 | 0x07, 0),
            (37 << 24 | 0x09_07, 0),
            (40 << 24 | 0x02_ff, 0),           // r2 += -1
            (22 << 24, 7),
            (44 << 24 | 0x00_fe, 0),           // r0 := g1
        ];
        let sound_table = 0x40usize;
        let grain_table = sound_table + 2 * SOUND_BYTES;
        let area = grain_table + words.len() * 8;
        let mut meta = vec![0u8; area];
        meta[0..4].copy_from_slice(b"SBlk");
        meta[4..8].copy_from_slice(&3u32.to_le_bytes());
        meta[0xc..0x10].copy_from_slice(&0x1234u32.to_le_bytes());
        meta[0x16..0x18].copy_from_slice(&2u16.to_le_bytes());
        meta[0x18..0x1a].copy_from_slice(&(words.len() as u16).to_le_bytes());
        meta[0x1a..0x1c].copy_from_slice(&1u16.to_le_bytes());
        meta[0x1c..0x20].copy_from_slice(&(sound_table as u32).to_le_bytes());
        meta[0x20..0x24].copy_from_slice(&(grain_table as u32).to_le_bytes());
        meta[0x34..0x38].copy_from_slice(&(area as u32).to_le_bytes());
        // sound entries: vol 100, group 1, pan 30, count, flags, grain offset
        for (i, (count, off)) in [(words.len() as u8 - 1, 0u32), (1, (words.len() as u32 - 1) * 8)].into_iter().enumerate() {
            let e = &mut meta[sound_table + i * SOUND_BYTES..];
            e[0] = 100;
            e[1] = 1;
            e[2..4].copy_from_slice(&30u16.to_le_bytes());
            e[4] = count;
            e[8..12].copy_from_slice(&off.to_le_bytes());
        }
        for (i, (w, d)) in words.iter().enumerate() {
            let o = grain_table + i * 8;
            meta[o..o + 4].copy_from_slice(&w.to_le_bytes());
            meta[o + 4..o + 8].copy_from_slice(&d.to_le_bytes());
        }
        // tone record at +0: priority 5, volume -6 (global 0), note 60, fine 0, pan -5 (random), ..., sample 0x40
        let mut tone = [0u8; 0x18];
        tone[0] = 5;
        tone[1] = (-6i8) as u8;
        tone[2] = 60;
        tone[4..6].copy_from_slice(&(-5i16).to_le_bytes());
        tone[10..12].copy_from_slice(&0x80ffu16.to_le_bytes());
        tone[16..20].copy_from_slice(&0x40u32.to_le_bytes());
        meta.extend_from_slice(&tone);
        // LFO record at +0x18: slot 1, target 2, link 0, wave 1
        meta.extend_from_slice(&[1, 2, 0, 1, 0, 0, 0x10, 0, 0, 0, 0, 0, 0x34, 0x12, 0, 0]);
        let data = vec![0u8; 0x80];
        let mut c = Vec::new();
        for w in [3u32, 2, 0x18, meta.len() as u32, 0x18 + meta.len() as u32, data.len() as u32] {
            c.extend_from_slice(&w.to_le_bytes());
        }
        c.extend_from_slice(&meta);
        c.extend_from_slice(&data);
        c
    }

    #[test]
    fn synthetic_v3_bank_maps_onto_the_v1_grain_model() {
        let b = Bank::parse(&synthetic()).unwrap();
        assert!(!b.is_mute());
        assert_eq!((b.signature.sounds, b.signature.grains, b.signature.vags, b.signature.id), (2, 13, 1, 0x1234));
        let g = &b.sounds[0].grains;
        assert_eq!(g.len(), 12);
        assert!(g.iter().all(Grain::v3));
        let t = g[0].tone().expect("type 9 = tone");
        assert_eq!((t.priority, t.volume, t.centre_note, t.pan, t.adsr1, t.sample), (5, -6, 60, -5, 0x80ff, 0x40));
        assert_eq!(g[0].delay, 3);
        assert_eq!((g[1].kind, g[1].u8_at(0), g[1].u8_at(1), g[1].u8_at(3), g[1].u16_at(6), g[1].u32_at(12)), (4, 1, 2, 1, 0x10, 0x1234));
        assert_eq!((g[2].kind, g[2].s16_at(0), g[2].s16_at(2), g[2].s16_at(4)), (25, 3, 2, 0));
        assert_eq!((g[3].kind, g[3].u32_at(0)), (26, 1500));
        assert_eq!((g[4].kind, g[4].s16_at(0)), (27, -10));
        assert_eq!((g[5].kind, g[5].s16_at(0), g[5].u8_at(2)), (30, -1, 0x7f));
        assert_eq!((g[6].s16_at(0), g[6].s16_at(2), g[6].s16_at(4)), (1, -5, 5));
        assert_eq!((g[7].s16_at(0), g[7].s16_at(2), g[7].s16_at(4)), (0, 1, 2));
        assert_eq!((g[8].kind, g[8].s16_at(0)), (35, 7));
        assert_eq!((g[9].s16_at(0), g[9].s16_at(2)), (7, 9));
        assert_eq!((g[10].kind, g[10].s16_at(0), g[10].s16_at(2)), (40, -1, 2));
        assert_eq!((g[11].kind, g[11].delay), (22, 7));
        let h = &b.sounds[1].grains[0];
        assert_eq!((h.kind, h.s16_at(0), h.s16_at(2)), (44, -2, 0));
        assert_eq!((b.sounds[1].volume, b.sounds[1].group, b.sounds[1].pan), (100, 1, 30));
        assert_eq!(b.data.len(), 0x80);
    }

    #[test]
    fn v3_tag_survives_a_snapshot_and_v1_grains_have_none() {
        use super::super::persist::{In, Out};
        let b = Bank::parse(&synthetic()).unwrap();
        let mut o = Out::new();
        b.save(&mut o);
        let back = Bank::load(&mut In::new(&o.0));
        assert_eq!(back, b);
        assert!(back.sounds[1].grains[0].v3());
        let v1 = Grain { kind: 30, delay: 0, p: [0; 32] };
        assert!(!v1.v3());
    }

    /// The real Veldin bank: env RC3_ISO = the R&C3 PAL image (LBA 1197139, 787 sectors).
    #[test]
    #[ignore]
    fn rc3_veldin_bank_parses() {
        use std::io::{Read, Seek, SeekFrom};
        let path = std::env::var("RC3_ISO").expect("set RC3_ISO");
        let mut f = std::fs::File::open(path).unwrap();
        f.seek(SeekFrom::Start(1_197_139 * 0x800)).unwrap();
        let mut c = vec![0u8; 787 * 0x800];
        f.read_exact(&mut c).unwrap();
        let b = Bank::parse(&c).unwrap();
        assert_eq!((b.signature.sounds, b.signature.grains, b.signature.vags), (321, 1107, 261));
        assert_eq!(b.sounds.len(), 321);
        let all: Vec<&Grain> = b.sounds.iter().flat_map(|s| s.grains.iter()).collect();
        assert_eq!(all.len(), 1107);
        let mut kinds = std::collections::BTreeMap::new();
        for g in &all {
            *kinds.entry(g.kind).or_insert(0u32) += 1;
            if g.kind == 26 {
                assert!(g.u32_at(0) <= 0x7fff);
            }
        }
        // census of our notes (tone = types 1 + 9 together)
        let want = [(1, 611), (4, 19), (20, 3), (21, 15), (22, 15), (24, 11), (25, 56), (26, 27), (27, 178), (28, 4), (29, 4), (30, 4), (31, 107), (32, 2), (33, 3), (34, 14), (35, 7), (36, 7), (40, 1), (41, 9), (42, 1), (43, 9)];
        assert_eq!(kinds.into_iter().collect::<Vec<_>>(), want.to_vec());
        for t in b.sounds.iter().flat_map(|s| s.tones()) {
            assert!((t.sample as usize) < b.data.len(), "tone sample {:#x} outside the data", t.sample);
        }
    }
}
