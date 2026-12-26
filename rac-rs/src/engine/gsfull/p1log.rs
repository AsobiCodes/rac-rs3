//! Debug only (R&C3 b22 W2, Florana's lake): `RAC_P1LOG=N` (decimal VU1 program id, as `vif::identify` tags a run) prints one
//! line per GIF tag of every XGKICK packet that program sends: the kick's VU address, the tag (NLOOP, EOP, PRE, PRIM, FLG, NREG,
//! REGS) and, for PACKED tags, the vertices' XYZF2 / XYZ2 / XYZF3 / XYZ3 box in GS pixels with how many carry the ADC bit (a
//! vertex that kicks no prim). `RAC_P1LOG_MAX` caps the lines (default 400). Off (one OnceLock read per XGKICK) when unset.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::OnceLock;

/// The program id asked for (None = off).
fn prog() -> Option<u8> {
    static P: OnceLock<Option<u8>> = OnceLock::new();
    *P.get_or_init(|| std::env::var("RAC_P1LOG").ok().and_then(|v| v.trim().parse().ok()))
}

fn take_line() -> bool {
    static MAX: OnceLock<u32> = OnceLock::new();
    static N: AtomicU32 = AtomicU32::new(0);
    let max = *MAX.get_or_init(|| std::env::var("RAC_P1LOG_MAX").ok().and_then(|v| v.parse().ok()).unwrap_or(400));
    N.fetch_add(1, Relaxed) < max
}

/// Is the packet log on for program `id`?
#[inline]
pub(super) fn on(id: u8) -> bool {
    prog().is_some_and(|p| p == id)
}

/// The summary of one PACKED tag's data (`qs` = its NLOOP * NREG qwords): vertices, ADC count, x / y / z boxes.
pub(super) fn packed(regs: u64, nreg: usize, qs: &[[u32; 4]]) -> String {
    let (mut n, mut adc) = (0, 0);
    let (mut x0, mut x1, mut y0, mut y1, mut z0, mut z1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN, u32::MAX, 0u32);
    for (i, q) in qs.iter().enumerate() {
        let r = (regs >> (4 * (i % nreg))) & 0xf;
        let (fog, three) = match r {
            0x4 => (true, false),
            0x5 => (false, false),
            0xc => (true, true),
            0xd => (false, true),
            _ => continue,
        };
        n += 1;
        // PACKED XYZF2 / XYZ2: bit 111 (word 3 bit 15) is ADC; XYZ3 / XYZF3 never kick a prim.
        if three || q[3] >> 15 & 1 != 0 {
            adc += 1;
        }
        let (x, y) = ((q[0] & 0xffff) as f32 / 16.0, (q[1] & 0xffff) as f32 / 16.0);
        let z = if fog { (q[2] >> 4) & 0xff_ffff } else { q[2] };
        (x0, x1, y0, y1, z0, z1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y), z0.min(z), z1.max(z));
    }
    if n == 0 {
        return String::from("no vertices");
    }
    format!("verts {n} adc {adc} x {x0:.1}..{x1:.1} y {y0:.1}..{y1:.1} z {z0:#x}..{z1:#x}")
}

/// One GIF tag of a kicked packet (`t` = the tag qword, `qs` = its data qwords).
pub(super) fn tag(kick_addr: usize, a: usize, t: [u32; 4], qs: &[[u32; 4]]) {
    if !take_line() {
        return;
    }
    let nloop = t[0] & 0x7fff;
    let eop = t[0] >> 15 & 1;
    let pre = t[1] >> 14 & 1;
    let prim = (t[1] >> 15) & 0x7ff;
    let flg = (t[1] >> 26) & 3;
    let nreg = ((t[1] >> 28) & 15) as usize;
    let nreg = if nreg == 0 { 16 } else { nreg };
    let regs = t[2] as u64 | (t[3] as u64) << 32;
    let body = if flg == 0 { packed(regs, nreg, qs) } else { format!("flg {flg} data {} qw", qs.len()) };
    eprintln!("p1log kick {kick_addr:#05x} tag {a:#05x} nloop {nloop} eop {eop} pre {pre} prim {prim:#x} nreg {nreg} regs {regs:#x}: {body}");
}

/// `RAC_P1LOG_TEX0=hex` (the low 48 bits of a TEX0 word, as ORACLE_GSTRACE takes them): the GS capture (gscap.rs `kick`) prints
/// every prim it kicks with that texture, drawn or not (ADC), with the registers that can reject it (lines share RAC_P1LOG_MAX).
pub(crate) fn tex0_on(tex0: u64) -> bool {
    static T: OnceLock<Option<u64>> = OnceLock::new();
    T.get_or_init(|| std::env::var("RAC_P1LOG_TEX0").ok().and_then(|v| u64::from_str_radix(v.trim().trim_start_matches("0x"), 16).ok()))
        .is_some_and(|t| t == tex0 & 0xffff_ffff_ffff)
}

/// One kicked prim of the asked texture: `regs` = (PRIM attrs, TEST, FRAME, ZBUF, SCISSOR, XYOFFSET, ALPHA) of its context.
pub(crate) fn gs_prim(field: u64, draw: bool, ty: u64, regs: [u64; 7], xy: &[(u16, u16, u32)]) {
    if !take_line() {
        return;
    }
    let v: Vec<String> = xy.iter().map(|&(x, y, z)| format!("({:.1},{:.1},{z:#x})", x as f32 / 16.0, y as f32 / 16.0)).collect();
    eprintln!(
        "p1log gs f{field} draw {} ty {ty} at {:#x} test {:#x} frame {:#x} zbuf {:#x} sc {:#x} xyoff {:#x} alpha {:#x} v {}",
        draw as u8, regs[0], regs[1], regs[2], regs[3], regs[4], regs[5], regs[6], v.join(" ")
    );
}

/// A run of the asked program starts at `addr` with its input at `top`: prints the input batch (GIF tag + NLOOP * 3 qwords, as
/// program 10 reads it) and the constants at 932..943 (matrices, GIF tag, scale, offset, fog), words in hex.
pub(super) fn run_start(addr: usize, top: usize, data: &[[u32; 4]]) {
    if !take_line() {
        return;
    }
    let q = |a: usize| data.get(a & 0x3ff).map_or(String::new(), |w| format!("{:08x} {:08x} {:08x} {:08x}", w[0], w[1], w[2], w[3]));
    let n = data.get(top & 0x3ff).map_or(0, |w| (w[0] & 0x7fff) as usize).min(64);
    let input: Vec<String> = (0..=3 * n).map(|k| q(top + k)).collect();
    let consts: Vec<String> = (932..944).map(q).collect();
    eprintln!("p1log run {addr:#06x} top {top:#05x} in [{}] consts [{}]", input.join(" | "), consts.join(" | "));
}

#[cfg(test)]
mod tests {
    use super::packed;

    fn xyzf(x: u32, y: u32, z: u32, adc: bool) -> [u32; 4] {
        [x * 16, y * 16, z << 4, if adc { 1 << 15 } else { 0 }]
    }

    #[test]
    fn p1log_packed_counts_adc_and_boxes_the_vertices() {
        // ST, RGBAQ, XYZF2 per vertex (regs 0x412), three vertices, the first with ADC.
        let st = [0; 4];
        let qs = [st, st, xyzf(2000, 2100, 5, true), st, st, xyzf(2048, 2050, 9, false), st, st, xyzf(1900, 2200, 7, false)];
        assert_eq!(packed(0x412, 3, &qs), "verts 3 adc 1 x 1900.0..2048.0 y 2050.0..2200.0 z 0x5..0x9");
    }

    #[test]
    fn p1log_packed_without_xyz_says_so() {
        assert_eq!(packed(0xe, 1, &[[0; 4]; 2]), "no vertices");
    }
}
