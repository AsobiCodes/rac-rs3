// Called after the normal Z test. Moby depth on a native overlay never writes
// framebuffer colour. Keep the texture's alpha test, the original Z mask and
// the vote sink. Destination-alpha and cover tests stay on the general path.
#[inline(always)]
unsafe fn depth_pixel(d: &Dst, pos: usize, z: u32, va: f32, u: f32, v: f32, q: f32) {
    let cx = d.cx;
    if !cx.zwrite { return; }
    if cx.ate && cx.afail != 2 && cx.atst != 1 {
        if cx.atst == 0 { return; }
        let mut c = [0, 0, 0, clampi(va as i32, 0, 255)];
        if cx.tme && cx.tcc {
            // The colour inputs do not enter any of the four alpha equations.
            tex_stage(d, &mut c, u, v, q);
        }
        if !atst_pass(cx, c[3]) { return; }
    }
    let depth = z & cx.zmask;
    *d.zp.add(pos) = depth;
    if cx.oz != 0 { super::gs_front::sink((cx.oz as *mut u32).add(pos), depth); }
}

// [b159 G1-2] A sprite that can only change the depth: the whole frame word is masked, no test can drop a pixel (Z ALWAYS, no alpha or
// destination alpha test). Its colour, blend and see-through work writes back what it read (a masked overlay pixel keeps its
// share, a vote of weight 0 keeps the pixel, the mask plane keeps a masked top byte), so filling the depth rows is exact. With a
// front layer only for depth 0, the far end: such a pixel is never in front of a model there. The depth clears of a field are
// such sprites (229,376 pixels, 3 to 4 ms on R&C3).
#[inline(always)]
fn depth_only_fill(d: &Dst, z: u32) -> bool {
    let cx = d.cx;
    cx.fbmsk == u32::MAX && (!cx.zte || cx.ztst == 1) && (!cx.ate || cx.atst == 1) && !cx.date && !cx.abe && !cx.ozonly && !cx.ocover &&
        (d.fr.is_null() || z & cx.zmask == 0) && !gspix_any()
}

unsafe fn depth_rows(d: &Dst, [x0, y0, x1, y1]: [i32; 4], z: u32, acc: &mut Acc) {
    let n = (x1 - x0 + 1) as usize;
    if d.cx.zwrite {
        for y in y0 as usize..=y1 as usize {
            std::slice::from_raw_parts_mut(d.zp.add(y * 1024 + x0 as usize), n).fill(z & d.cx.zmask);
        }
    }
    let px = n as u64 * (y1 - y0 + 1) as u64;
    acc.cover += px;
    acc.written += px;
}

// Fullscreen copies use Cs * FIX/128 with FIX = 128. Neither RGB nor
// alpha depends on the destination except through the write mask.
#[inline(always)]
fn plain_sprite(d: &Dst) -> bool {
    let cx = d.cx;
    let copy = !cx.abe || (cx.ba == 0 && cx.bb >= 2 && cx.bc >= 2 && cx.bd >= 2 && cx.fix == 128);
    copy && cx.fpsm == 0 && d.fr.is_null() && !cx.ozonly && !cx.ocover && !cx.ovl &&
        !cx.fge && !cx.date && (!cx.ate || cx.atst == 1) && (!cx.zte || cx.ztst == 1) && !gspix_any()
}

#[inline(never)]
unsafe fn sprite_row(d: &Dst, x0: u32, y: u32, us: &[f32], v: f32, b: Vtx, acc: &mut Acc) {
    let cx = d.cx;
    let vertex = b.rgba.map(i32::from);
    for (col, &u) in us.iter().enumerate() {
        let x = x0 + col as u32;
        let mut c = vertex;
        if cx.tme { tex_stage(d, &mut c, u, v, 1.0); }
        if cx.zwrite { *d.zp.add((y * 1024 + x) as usize) = b.z & cx.zmask; }
        let p = d.fb.add(a32(d.l, cx.fbp, cx.fbw, x, y)) as *mut u32;
        if cx.fba { c[3] |= 0x80; }
        let mut color = u32::from_le_bytes(c.map(|k| k as u8));
        if cx.fbmsk != 0 { color = (color & !cx.fbmsk) | (p.read_unaligned() & cx.fbmsk); }
        p.write_unaligned(color);
    }
    acc.cover += us.len() as u64;
    acc.written += us.len() as u64;
}
