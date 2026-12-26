//! PAL result panel and load marker. The score routine formats its own time,
//! tokens and reward at 4db32c..4db81c. 413380 passes these strings to the
//! locked text reader. Do not recalculate totals, time or the award animation.
use super::{
    instruments::{Batch, ink, size},
    rd,
};
use ee_oracle::cpu::Cpu;
use rac_engine::ui::{accents::Accent, instruments::Gauge};

pub(super) fn plate(c: &Cpu, b: &mut Batch, quad: bool) -> Option<()> {
    let r = &c.mem.ram;
    let [w, h] = size(r)?;
    let [a, d, e, f] = [4, 5, 6, 7].map(|i| c.g(i) as i32 as f32);
    let (x, y, dx, dy, colour) = if quad {
        (e, a, f - e, d - a, c.g(8) as u32)
    } else {
        (a, d, e, f, rd(r, c.g(29) as u32 & 0x1ff_ffff)?)
    };
    if !(0.0..=w).contains(&dx) || !(0.0..=h).contains(&dy) {
        return None;
    }
    let rect = [x / w, y / h, dx / w, dy / h];
    let alpha = ink(colour).a as f32 / 255.;
    if !quad && c.g(10) == 1 {
        b.hud.gauges.push(Gauge::Segment {
            rect,
            ink: ink(colour),
        });
    } else if quad && dx == w && dy == h {
        b.boards.push(Accent::Strip {
            rect,
            alpha,
            edge: false,
        });
    } else {
        b.hud.gauges.push(Gauge::Panel {
            rect,
            opacity: alpha,
        });
    }
    Some(())
}

pub(super) fn spinner(c: &Cpu, b: &mut Batch) -> Option<()> {
    let r = &c.mem.ram;
    let [w, h] = size(r)?;
    let [x, y, dx, dy] = [4, 5, 6, 7].map(|i| c.g(i) as i32 as f32);
    if dx != 64. || dy != 64. {
        return None;
    }
    let centre = [(x + dx / 2.) / w, (y + dy / 2.) / h];
    b.accents.push(Accent::Socket {
        at: centre,
        radius: dy * 0.49 / h,
        edge: false,
        alpha: 0.88,
    });
    Some(())
}

// The game already reduced its own counter modulo 55 at 4d5d08. Use
// exactly the submitted angle, in radians. All four bounds are 12.4.
pub(super) fn rotation(c: &Cpu, b: &mut Batch) -> Option<()> {
    let [w, h] = size(&c.mem.ram)?;
    let f = |i: usize| f32::from_bits(c.f[i]);
    let (x, y, angle) = (f(12) / (16. * w), f(13) / (16. * h), f(16));
    if !angle.is_finite() || !(0.0..=1.).contains(&x) || !(0.0..=1.).contains(&y) {
        return None;
    }
    if c.g(4) != 64 || c.g(5) != 64 {
        return None;
    }
    b.accents.push(Accent::Spinner {
        at: [x, y],
        radius: 64. * 0.35 / h,
        angle,
    });
    Some(())
}
