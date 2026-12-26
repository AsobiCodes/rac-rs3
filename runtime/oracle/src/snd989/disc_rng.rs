//! The 989snd driver's R250 table for a cold R&C2 boot, read from the player's own disc at run time (never shipped).
//!
//! R&C2's oracle HLE does not run the IOP, so on a cold boot there is no module in IOP RAM and `rng_from_iop` finds nothing:
//! the driver fell back to an all-zero table, which XORs to 0 forever (GitHub rac-rs2#19: sound 0xab's random-wait grain 26
//! then waits 0 and the loop runs to the grain guard on every start). Retail's table is the module's pristine .data and is
//! never reseeded [C our notes "RNG"]. R&C2's copy of the module sits in the WAD-compressed IOP module pack
//! at sector 10 of `G/MISC.WAD` (the boot's `sceCdRead MISC.WAD+10 x367`, our notes) [C: USA disc, 367 sectors, module
//! "989snd_Library" ELF at 0xfa100 of the unpacked blob]. Its layout is not R&C1's: sine table at module 0x1a3e0, R250 index
//! word at 0x1b5d0, table at 0x1b5d4 (R&C1: 0x17d60 / 0x18f40 / 0x18f44); the table's contents and the first outputs
//! (1173, 53403, 52352, ...) are the same [C].

use super::irx::{Irx, MODULE_989SND};
use super::rng::{Rng250, LEN};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const SECTOR: usize = 2048;
/// The IOP module pack: sectors into `G/MISC.WAD`.
const PACK_SECTOR: u32 = 10;
/// Biggest pack read (the real one is 367 sectors).
const MAX_PACK_SECTORS: usize = 4096;
/// Biggest unpacked module pack (the real one is about 1 MiB): a crafted pack stops here instead of growing to ~600 MiB.
const MAX_UNPACKED: usize = 64 << 20;
/// Module distance from the start of the 2048-entry sine table to the R250 table: R&C2 0x11f4, R&C1 0x11e4, R&C3 0x5f8
/// [C: R&C3 PAL module file, sine 0x1d294, table 0x1d88c, first outputs 1173, 53403, 52352 as R&C1 / R&C2].
const SINE_TO_TABLE: [usize; 3] = [0x11f4, 0x11e4, 0x5f8];

fn rd(f: &mut File, lba: u32, n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; n * SECTOR];
    f.seek(SeekFrom::Start(lba as u64 * SECTOR as u64)).ok()?;
    f.read_exact(&mut b).ok()?;
    Some(b)
}

fn le32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// (lba, size) of the entry `name` (";1" version suffix ignored) in the ISO9660 directory at `lba` / `size`.
fn dir_find(f: &mut File, lba: u32, size: u32, name: &str) -> Option<(u32, u32)> {
    if size == 0 || size > 1 << 20 {
        return None;
    }
    let d = rd(f, lba, (size as usize).div_ceil(SECTOR))?;
    let mut o = 0;
    while o < size as usize {
        let l = *d.get(o)? as usize;
        if l == 0 {
            o = (o / SECTOR + 1) * SECTOR;
            continue;
        }
        let nl = *d.get(o + 32)? as usize;
        let n = String::from_utf8_lossy(d.get(o + 33..o + 33 + nl)?);
        if n.trim_end_matches(";1") == name {
            return Some((le32(&d, o + 2)?, le32(&d, o + 10)?));
        }
        o += l;
    }
    None
}

/// The R250 state in a 989snd module image (file bytes of the ELF): found through the sine table, index word 0 before the
/// table, no zero words in it. Pure; `None` when no layout matches.
pub fn rng_from_module_bytes(elf: &[u8]) -> Option<Rng250> {
    let cos = sine_head();
    let sine = elf.windows(cos.len()).position(|w| w == &cos[..])?;
    for d in SINE_TO_TABLE {
        let t = sine + d;
        let (Some(ix), Some(raw)) = (le32(elf, t - 4), elf.get(t..t + 2 * LEN)) else { continue };
        let tab: [u16; LEN] = std::array::from_fn(|k| u16::from_le_bytes([raw[2 * k], raw[2 * k + 1]]));
        if ix == 0 && tab.iter().filter(|&&v| v == 0).count() < 8 {
            return Rng250::from_state(tab, 0).ok();
        }
    }
    None
}

/// The LIVE R250 state of an R&C2 989snd module inside an IOP RAM image (a PCSX2 state): every sine-table copy is tried,
/// the table sits 0x11f4 after it, the index word (< 250) just before. Only the R&C2 layout; R&C1 images are handled by
/// `driver::rng_from_iop`. Pure; `None` when no copy fits.
pub fn rng_from_ram_image(iop: &[u8]) -> Option<Rng250> {
    let cos = sine_head();
    let mut from = 0;
    let mut first: Option<Rng250> = None;
    while let Some(p) = iop.get(from..)?.windows(cos.len()).position(|w| w == &cos[..]) {
        let s = from + p;
        from = s + 1;
        let Some(t) = s.checked_add(SINE_TO_TABLE[0]) else { continue };
        let (Some(ix), Some(raw)) = (le32(iop, t - 4), iop.get(t..t + 2 * LEN)) else { continue };
        let tab: [u16; LEN] = std::array::from_fn(|k| u16::from_le_bytes([raw[2 * k], raw[2 * k + 1]]));
        if (ix as usize) < LEN && tab.iter().filter(|&&v| v == 0).count() < 8 {
            // A copy whose index has moved was drawn from: it is the live module. A pristine copy (index 0: the module pack buffer
            // or an unrelocated load image, same table as the live one at its start) must not hide it. Real R&C2 states: the live
            // module is at IOP 0x168e10, the pristine one at 0x1bb880 (early states only); else the first passing copy.
            if ix != 0 {
                return Rng250::from_state(tab, ix as usize).ok();
            }
            if first.is_none() {
                first = Rng250::from_state(tab, 0).ok();
            }
        }
    }
    first
}

fn sine_head() -> Vec<u8> {
    (0..64).flat_map(|i| (((0x7fff as f64) * (2.0 * std::f64::consts::PI * i as f64 / 2048.0).cos()) as i16).to_le_bytes()).collect()
}

/// The initial R250 state of the 989snd module of an R&C2 disc image (PAL or USA). None when the disc has no such pack.
pub fn rc2_disc_rng(f: &mut File) -> Option<Rng250> {
    let pvd = rd(f, 16, 1)?;
    if pvd.get(1..6) != Some(b"CD001".as_slice()) {
        return None;
    }
    let (rl, rs) = (le32(&pvd, 156 + 2)?, le32(&pvd, 156 + 10)?);
    let (gl, gs) = dir_find(f, rl, rs, "G")?;
    let (ml, _) = dir_find(f, gl, gs, "MISC.WAD")?;
    let first = rd(f, ml.checked_add(PACK_SECTOR)?, 1)?;
    if !crate::wad::is_wad(&first) {
        return None;
    }
    let n = crate::wad::compressed_size(&first).div_ceil(SECTOR);
    if n == 0 || n > MAX_PACK_SECTORS {
        return None;
    }
    let raw = rd(f, ml.checked_add(PACK_SECTOR)?, n)?;
    let pack = crate::wad::decompress_capped(&raw, MAX_UNPACKED).ok()?;
    let elf = Irx::find_in_blob(&pack, MODULE_989SND)?;
    rng_from_module_bytes(elf)
}

/// R&C3 has no ISO9660 data files: its IOP module pack is a WAD block of the image. [b159 R6-3] Where it lies is asked from the disc's
/// own table of contents at sector 1001, as the game's boot does: word 0x64c (the first sector of section 1) + word 0x658 (the offset
/// of its second entry) [C both images: PAL SCES-52456 671811, compressed 481361 bytes; USA SCUS-97353 675461 + 10 = 675471, 480328
/// bytes]. It was the PAL number for every disc: on the USA disc that sector is empty, the random table stayed zero, and the looping
/// sounds filled every voice. The pack must unpack and hold the module, so other discs answer None.
const RC3_TOC_LBA: u32 = 1001;

fn rc3_pack_lba(toc: &[u8]) -> Option<u32> {
    le32(toc, 0x64c)?.checked_add(le32(toc, 0x658)?).filter(|&l| l > RC3_TOC_LBA)
}

/// The raw 989snd module ELF of an R&C3 image (None for any other disc).
pub fn rc3_disc_module(f: &mut File) -> Option<Vec<u8>> {
    let toc = rd(f, RC3_TOC_LBA, 1)?;
    let lba = rc3_pack_lba(&toc)?;
    let first = rd(f, lba, 1)?;
    if !crate::wad::is_wad(&first) {
        return None;
    }
    let n = crate::wad::compressed_size(&first).div_ceil(SECTOR);
    if n == 0 || n > MAX_PACK_SECTORS {
        return None;
    }
    let raw = rd(f, lba, n)?;
    let pack = crate::wad::decompress_capped(&raw, MAX_UNPACKED).ok()?;
    Irx::find_in_blob(&pack, MODULE_989SND).map(|e| e.to_vec())
}

/// The initial R250 state of the 989snd module of an R&C3 image. None when the disc has no such pack.
pub fn rc3_disc_rng(f: &mut File) -> Option<Rng250> {
    rng_from_module_bytes(&rc3_disc_module(f)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [b159 R6-3] The words of the USA disc's table of contents.
    #[test]
    fn the_r3_pack_is_found_through_the_disc_header() {
        let mut toc = vec![0u8; SECTOR];
        assert_eq!(rc3_pack_lba(&toc), None);
        toc[0x64c..0x650].copy_from_slice(&675_461u32.to_le_bytes());
        toc[0x658..0x65c].copy_from_slice(&10u32.to_le_bytes());
        assert_eq!(rc3_pack_lba(&toc), Some(675_471));
        toc[0x64c..0x650].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(rc3_pack_lba(&toc), None);
    }

    /// R&C3 (env RC3_ISO): the module pack unpacks, the module and its R250 table are found, the first outputs are retail's.
    #[test]
    #[ignore]
    fn rc3_disc_table() {
        let mut f = File::open(std::env::var("RC3_ISO").expect("set RC3_ISO")).unwrap();
        let m = rc3_disc_module(&mut f).expect("989snd module in the R&C3 pack");
        let cos = sine_head();
        let sine = m.windows(cos.len()).position(|w| w == &cos[..]);
        let by_out: Vec<usize> = (0..m.len().saturating_sub(600)).step_by(2).filter(|&o| {
            let w = |k: usize| u16::from_le_bytes([m[o + 2 * k], m[o + 2 * k + 1]]);
            w(0) ^ w(0x67) == 1173 && w(1) ^ w(0x68) == 53403
        }).collect();
        eprintln!("module {:#x} bytes, sine {:x?}, tables by first outputs {:x?}", m.len(), sine, by_out);
        let mut r = rc3_disc_rng(&mut f).expect("R250 table");
        assert_eq!([r.next(), r.next(), r.next()], [1173, 53403, 52352]);
    }

    /// A fake module: junk, the sine head, junk up to `delta`, the index word, the table (all nonzero).
    fn fake(delta: usize, ix: u32) -> Vec<u8> {
        let cos: Vec<u8> = (0..64).flat_map(|i| (((0x7fff as f64) * (2.0 * std::f64::consts::PI * i as f64 / 2048.0).cos()) as i16).to_le_bytes()).collect();
        let mut v = vec![0xabu8; 100];
        v.extend_from_slice(&cos);
        v.resize(100 + delta - 4, 0x55);
        v.extend_from_slice(&ix.to_le_bytes());
        for k in 0..LEN {
            v.extend_from_slice(&(k as u16 * 7 + 1).to_le_bytes());
        }
        v
    }

    #[test]
    fn module_table_is_found_for_both_layouts_and_is_not_zero() {
        for d in SINE_TO_TABLE {
            let r = rng_from_module_bytes(&fake(d, 0)).expect("table found");
            let (t, i) = r.state();
            assert_eq!(i, 0);
            assert_eq!(t[0], 1);
            assert_eq!(t[249], 249 * 7 + 1);
            // the stream is no longer stuck at 0: random waits (rand % 101) hit 0 only about once in 101 draws
            let mut r = r;
            let zeros = (0..10_000).filter(|_| r.next_mod(101) == 0).count();
            assert!((20..300).contains(&zeros), "{zeros} zero waits in 10000 draws");
        }
        assert!(rng_from_module_bytes(&fake(0x11f4, 5)).is_none(), "a used index word is refused");
        assert!(rng_from_module_bytes(&[0u8; 5000]).is_none());
    }

    /// The real R&C2 discs (each skipped without its file): the module's table starts the R250 stream 1173, 53403, 52352,
    /// 35341, 27497, 54011 (the same as R&C1's, our notes).
    fn disc_state(env: &str, default: &str) {
        let p = std::env::var(env).unwrap_or_else(|_| default.into());
        let Ok(mut f) = File::open(&p) else {
            eprintln!("skip: no disc {p}");
            return;
        };
        let mut r = rc2_disc_rng(&mut f).expect("989snd module on the R&C2 disc");
        assert_eq!(r.state().1, 0);
        assert_eq!([(); 6].map(|_| r.next()), [1173, 53403, 52352, 35341, 27497, 54011]);
    }

    #[test]
    fn usa_disc_module_state() {
        disc_state("RC2_USA_ISO", "./rac2/usa/disc/Ratchet & Clank - Going Commando (USA) (v2.00).iso");
    }

    #[test]
    fn pal_disc_module_state() {
        disc_state("RC2_PAL_ISO", "./Ratchet & Clank 2 (Europe, Australia) (En,Fr,De,Es,It).iso");
    }

    #[test]
    fn pristine_copy_below_the_live_one_does_not_win() {
        // pristine copy (index 0) first, live copy (index 37, different table) above it
        let mut img = fake(0x11f4, 0);
        img.resize(6000, 0);
        let mut live = fake(0x11f4, 37);
        for b in live.iter_mut().skip(100 + 128 + 0x11f0).step_by(2) {
            *b = b.wrapping_add(1);
        }
        img.extend_from_slice(&live);
        assert_eq!(rng_from_ram_image(&img).unwrap().state().1, 37);
        // only pristine copies: the first one
        let mut two = fake(0x11f4, 0);
        two.resize(6000, 0);
        two.extend_from_slice(&fake(0x11f4, 0));
        assert_eq!(rng_from_ram_image(&two).unwrap().state().1, 0);
    }

    /// Real PCSX2 state images (A3 m4 / m5): `cargo test -- --ignored real_states --nocapture`.
    #[test]
    #[ignore]
    fn real_states() {
        let r2 = ["0000", "0300", "0500"].map(|n| format!("./rac2/states/fg1/{n}/iopMemory.bin"));
        let r1 = ["./oracle/states/fg1/0_0001/iopMemory.bin".to_string()];
        for (p, is_r2) in r2.iter().map(|p| (p, true)).chain(r1.iter().map(|p| (p, false))) {
            let Ok(iop) = std::fs::read(p) else { eprintln!("skip {p}"); continue };
            let cos = sine_head();
            let copies = iop.windows(cos.len()).enumerate().filter(|(_, w)| *w == &cos[..]).count();
            let mut r = super::super::driver::rng_from_iop(&iop).expect("table");
            let (ix, first) = (r.state().1, r.next());
            eprintln!("{p}: sine copies {copies}, rng_from_iop index {ix}, first output {first}");
            // [b87 R2, review86 B2 n3] R&C2 images: the R&C2 layout answers, with a real index and a full table; R&C1 images: it never does.
            let layout = rng_from_ram_image(&iop);
            if is_r2 {
                let l = layout.unwrap_or_else(|| panic!("{p}: no R&C2-layout table"));
                assert!(l.state().1 < 250 && l.state().0.iter().all(|&w| w != 0), "{p}: index and table of the R&C2 layout");
                assert_eq!(l.state().1, ix, "{p}: rng_from_iop answers with the R&C2 layout");
            } else {
                assert!(layout.is_none(), "{p}: an R&C1 image has no R&C2-layout table");
            }
        }
    }

    #[test]
    fn live_table_in_a_ram_image() {
        // an IOP image: junk, a decoy sine copy with no table behind it, then the real module data with index 37
        let mut img = vec![0u8; 64];
        img.extend(fake(0x11f4, 37).iter().take(100 + 128));
        img.resize(5000, 0);
        let m = fake(0x11f4, 37);
        let at = img.len();
        img.extend_from_slice(&m);
        let r = rng_from_ram_image(&img).expect("live state");
        assert_eq!(r.state().1, 37);
        assert_eq!(r.state().0[3], 3 * 7 + 1);
        let _ = at;
        assert!(rng_from_ram_image(&fake(0x11f4, 300)).is_none(), "index out of range");
        assert!(rng_from_ram_image(&vec![0u8; 9000]).is_none());
    }
}
