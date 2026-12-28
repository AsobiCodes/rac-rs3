//! A bit means that at least one touch may reach a root in this XY cell.
//! Only empty cells skip veg_touch. Never use a previous frame's coverage.
use super::{GatedQueue, OBJ_N, TRAIL_N, VegU};
use bytemuck::{Pod, Zeroable};

const SIDE: usize = 128;
const CELL: f32 = 2.;
const LIMIT: f32 = 8192.;

// Keep the entire old payload as a prefix, including the tint table.
// The capture writer, clipping and occlusion still receive a plain VegU.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Extended {
    base: VegU,
    origin: [f32; 4],
    rows: [[u32; 4]; SIDE],
}

const BASE: u64 = std::mem::size_of::<VegU>() as u64;
const EXTENDED: u64 = std::mem::size_of::<Extended>() as u64;
const _: () = {
    assert!(TRAIL_N == 8 && OBJ_N == 40);
    assert!(BASE == 106 * 16);
    assert!(EXTENDED == BASE + 129 * 16 && EXTENDED <= 16384);
};

pub(super) fn enabled() -> bool {
    crate::devtune::f32("veg_touch_grid", 0.) > 0.5
        && crate::devtune::f32("studio_lush", 0.) == 0.
        && ["RAC_WGSL_DIR", "RAC_E28_TAP"].iter().all(|k| std::env::var_os(k).is_none())
}

pub(super) fn active(src: &str) -> bool {
    src.contains("fn veg_touch_empty(") && src.contains("touch_rows: array<vec4<u32>, 128>")
}

pub(super) fn uniform_size(src: &str) -> u64 {
    if active(src) { EXTENDED } else { BASE }
}

pub(super) fn upload(queue: &GatedQueue, buffer: &wgpu::Buffer, u: &VegU, eye: [f32; 3]) {
    if buffer.size() == EXTENDED {
        let mut frame = Extended { base: *u, origin: [0.; 4], rows: [[0; 4]; SIDE] };
        frame.cover(eye);
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&frame));
    } else {
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(u));
    }
}

impl Extended {
    fn cover(&mut self, eye: [f32; 3]) {
        let [trail, objects, radius, ring] = self.base.a;
        // A jet has a separate shape and direction. Keep the whole original
        // loop on such frames, even if the ordinary touch list is empty.
        if self.base.burn.jh[0] != 0.
            || !eye.iter().all(|x| x.abs() < LIMIT)
            || !(0.0..=TRAIL_N as f32).contains(&trail) || trail.fract() != 0.
            || !(0.0..=OBJ_N as f32).contains(&objects) || objects.fract() != 0.
            || !(radius > 0. && radius <= 64. && ring > 0. && ring <= 64.)
            || !self.base.act.iter().flatten().all(|v| v.abs() < LIMIT)
        {
            return;
        }
        let count = trail as usize;
        let origin = [eye[0], eye[1]].map(|x| (x / CELL).floor() * CELL - 128.);
        for i in 0..count {
            // Include the degenerate last segment, also the only one at birth.
            self.mark(origin, self.base.act[i], self.base.act[(i+1).min(count-1)], radius);
        }
        for j in 0..objects as usize {
            let q = self.base.act[TRAIL_N + j];
            if !(q[3] > 0. && q[3] <= 64.) { return; }
            self.mark(origin, q, q, q[3] + ring);
        }
        // Publish validity only after all active records have been handled.
        self.origin = [origin[0], origin[1], 1., 0.];
    }

    fn mark(&mut self, origin: [f32; 2], a: [f32; 4], b: [f32; 4], radius: f32) {
        // A clamped point on the segment is within its endpoint box. Ignore
        // height and strength. Under LIMIT even the largest subtraction has
        // f32 spacing <= 1/512 m. Allow 1/8 m for the full chain through
        // interpolation, radius, distance and GPU cell conversion.
        let pad = f64::from(radius) + 0.125;
        let axis = |k: usize| {
            let cell = |v: f64| ((v - f64::from(origin[k])) / f64::from(CELL)).floor() as i32;
            let lo = cell(f64::from(a[k].min(b[k])) - pad);
            let hi = cell(f64::from(a[k].max(b[k])) + pad);
            (lo.max(0), hi.min(SIDE as i32 - 1))
        };
        let (x0, x1) = axis(0);
        let (y0, y1) = axis(1);
        if x0 > x1 || y0 > y1 { return; }
        let mask = (u128::MAX << x0) & (u128::MAX >> (127 - x1));
        let words = [mask as u32, (mask >> 32) as u32, (mask >> 64) as u32, (mask >> 96) as u32];
        for row in &mut self.rows[y0 as usize..=y1 as usize] {
            for (dst, bits) in row.iter_mut().zip(words) { *dst |= bits; }
        }
    }
}
