// [FPS7] Part of gs_raster.rs (include!). A sprite of one colour whose every pixel does the same: the full-screen depth clears, frame
// alpha fills and colour passes a level sends every field (R&C3 map 8: three of 229,376 pixels, two thirds of the raster's time). `shade`
// and `overlay_px_s` read and wrote up to eight planes a pixel for them. The rows here do the same arithmetic with everything that is
// constant taken out; whatever is not on the list goes the general way. Test: `flat_sprites_draw_what_shade_draws`.

/// What a flat sprite does to a pixel that passes the Z test.
struct Flat {
    /// The frame's bits the sprite writes, and `Some`: the colour blend per channel, out = ((mul Cd + add[k]) >> 7) + (Cd if `dst`, else con[k]).
    mask: u32,
    blend: Option<Blend>,
    /// Without a blend: the word written.
    word: u32,
    clamp: bool,
    /// The mask plane's entry for every pixel (None: it keeps what it has).
    entry: Option<u16>,
}
struct Blend { mul: i32, add: [i32; 3], dst: bool, con: [i32; 3] }

fn flat_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::devtune::f32("gs_flat", 1.) >= 0.5)
}

/// None: a pixel of it needs `shade`.
#[inline(never)]
fn flat_of(d: &Dst, v: &Vtx) -> Option<Flat> {
    let cx = d.cx;
    if cx.tme || cx.fge || cx.date || cx.ozonly || cx.ocover || cx.fpsm > 1 || gspix_any() || !flat_on() {
        return None;
    }
    let c = v.rgba.map(i32::from);
    if cx.ate && !atst_pass(cx, c[3]) {
        return None;
    }
    let abe = cx.abe && !(cx.pabe && c[3] < 128);
    let alpha = if cx.fpsm == 1 { 0 } else { (c[3] | if cx.fba { 0x80 } else { 0 }) as u32 };
    let top = alpha << 24;
    let write = if cx.fpsm == 1 { 0xff_ffff } else { u32::MAX };
    if cx.ovl {
        // Only with the colour masked: the see-through share, boost, subtract and depth-vote planes then keep what they hold. An effect
        // pixel in front of a model lands in the front layer (`front_of`): depth 0 without a test never does.
        if cx.fbmsk & 0xff_ffff != 0xff_ffff || !(d.fr.is_null() || (v.z & cx.zmask == 0 && (!cx.zte || cx.ztst == 1))) {
            return None;
        }
        // The two passes of the mask plane (gs_mask.rs `px`): they read it.
        if cx.om != 0 && abe && cx.ba == 0 && cx.bc == 1 && cx.bd == 1 && matches!(cx.bb, 1 | 2) {
            return None;
        }
        let entry = if cx.om == 0 || cx.fpsm != 0 { None } else { match cx.fbmsk >> 24 { 0 => Some(alpha as u16 + 1), 0xff => None, _ => Some(0) } };
        return Some(Flat { mask: write & !cx.fbmsk, blend: None, word: top, clamp: false, entry });
    }
    if !d.fr.is_null() {
        return None;
    }
    let rgb = c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16;
    let blend = if abe {
        let cf = match cx.bc { 0 => c[3], 1 if cx.fpsm == 0 => return None, 1 => 0x80, _ => cx.fix };
        let own = |s: u8, k: usize| if s == 0 { c[k] } else { 0 };
        Some(Blend {
            mul: cf * ((cx.ba == 1) as i32 - (cx.bb == 1) as i32),
            add: std::array::from_fn(|k| cf * (own(cx.ba, k) - own(cx.bb, k))),
            dst: cx.bd == 1,
            con: std::array::from_fn(|k| own(cx.bd, k)),
        })
    } else {
        None
    };
    Some(Flat { mask: write & !cx.fbmsk, blend, word: top | rgb, clamp: cx.colclamp, entry: None })
}

/// Draws the rectangle (inclusive, inside 0..1023).
#[inline(never)]
unsafe fn flat_rows(d: &Dst, f: &Flat, [x0, y0, x1, y1]: [i32; 4], z: u32, acc: &mut Acc) {
    const W: usize = 64;
    let cx = d.cx;
    let zs = z & cx.zmask;
    for y in y0 as u32..=y1 as u32 {
        let mut x = x0 as u32;
        while x <= x1 as u32 {
            // Up to the end of the 64-pixel page: one address base.
            let n = ((x | 63).min(x1 as u32) - x + 1) as usize;
            let pos = (y * 1024 + x) as usize;
            let mut pass = [u32::MAX; W];
            let mut hit = n;
            if cx.zte && cx.ztst != 1 {
                let zr = std::slice::from_raw_parts(d.zp.add(pos), n);
                hit = 0;
                for (p, &zd) in pass.iter_mut().zip(zr) {
                    let zd = zd & cx.zmask;
                    let ok = match cx.ztst { 0 => false, 2 => zs >= zd, _ => zs > zd };
                    *p = 0u32.wrapping_sub(ok as u32);
                    hit += ok as usize;
                }
            }
            acc.cover += n as u64;
            acc.zfail += (n - hit) as u64;
            acc.written += hit as u64;
            if hit != 0 {
                let all = hit == n;
                if cx.zwrite {
                    let zr = std::slice::from_raw_parts_mut(d.zp.add(pos), n);
                    if all { zr.fill(zs) } else { zr.iter_mut().zip(&pass).for_each(|(q, &p)| *q = (*q & !p) | (zs & p)); }
                }
                if let Some(e) = f.entry {
                    let m = std::slice::from_raw_parts_mut((cx.om as *mut u16).add(pos), n);
                    m.iter_mut().zip(&pass).for_each(|(q, &p)| *q = (*q & !p as u16) | (e & p as u16));
                }
                if f.mask != 0 {
                    flat_words(d, f, x, y, &pass[..n]);
                }
            }
            x += n as u32;
        }
    }
}

/// The frame words of one run inside a 64-pixel page.
#[inline(always)]
unsafe fn flat_words(d: &Dst, f: &Flat, x: u32, y: u32, pass: &[u32]) {
    let cx = d.cx;
    let page = (y / 32).wrapping_mul(cx.fbw).wrapping_add(x / 64);
    let base = cx.fbp.wrapping_mul(256).wrapping_add(page.wrapping_mul(8192));
    let at = &d.l.l32[(((y & 31) << 6) | (x & 63)) as usize..][..pass.len()];
    let word = |o: u32| d.fb.add((base.wrapping_add(o) & 0x3f_ffff) as usize) as *mut u32;
    let mut old = [0u32; 64];
    old.iter_mut().zip(at).for_each(|(w, &o)| *w = word(o).read_unaligned());
    let mut new = [f.word; 64];
    if let Some(b) = &f.blend {
        for (w, &o) in new[..pass.len()].iter_mut().zip(&old) {
            let mut v = f.word & 0xff00_0000;
            for k in 0..3 {
                let cd = (o >> (8 * k) & 0xff) as i32;
                let t = ((b.mul * cd + b.add[k]) >> 7) + if b.dst { cd } else { b.con[k] };
                v |= ((if f.clamp { t.max(0).min(255) } else { t & 0xff }) as u32) << (8 * k);
            }
            *w = v;
        }
    }
    for (i, &o) in at.iter().enumerate() {
        let m = f.mask & pass[i];
        word(o).write_unaligned((old[i] & !m) | (new[i] & m));
    }
}
