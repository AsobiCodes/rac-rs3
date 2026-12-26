//! C430/C431. Restrict ownership to complete, plain, single-row tier
//! awards. Mixed messages, first-time help, art and reveal cards stay put.
use super::{Art, exit_flag, LEVEL, LOADER, STEP, Span, eligible};
use crate::{menu_sites, orbit_notices, pause_root::rd};
use ee_oracle::cpu::Cpu;
use rac_engine::draw_gate::Row;

pub(super) struct Tier {
    pub(super) level: u32,
    pub(super) caller: Span,
    pub(super) paint: Span,
    pub(super) get: u32,
    pub(super) heap: u32,
    pub(super) font_ptr: u32,
    pub(super) font: u32,
}

pub(super) fn claim(c: &Cpu, _: &'static str) -> Option<u64> {
    let ram = &c.mem.ram;
    if !eligible()
        || crate::pause_root::paused()
        || rd(ram, LOADER)? != 5
        || exit_flag(ram)? != 0 // [b159 P11c-1]
        || super::dialog(ram)? != 0
    {
        return None;
    }
    let level = rd(ram, LEVEL)?;
    let site = SITES
        .iter()
        .find(|t| t.level == level && t.paint.0 == c.pc && t.caller.0 + 0x7c == c.g(31) as u32)?;
    let slot = rd(ram, site.heap)?.checked_add(0x1fca8 + 0x4610)?;
    if !site.caller.valid(c)
        || !(0x100000..=0x1fffd00).contains(&slot)
        || c.g(4) as u32 != slot
        || c.g(16) as u32 != slot
        || rd(ram, slot + 0x1a8)? != 0
        || rd(ram, slot + 0x1a4)? != 1
        || rd(ram, slot + 0x190)? != 1
        || rd(ram, slot + 0x1b8)? != slot + 0x88
        || rd(ram, slot + 0x198)? > 150
    {
        return None;
    }
    // As in C08, the font setter must already be a no-op. Its two GP
    // words, and the post queue's heap pointer, move on five overlays.
    if rd(ram, 0x1d55e8)? != 1
        || rd(ram, site.font_ptr)? != site.font
        || rd(ram, site.font_ptr + 4)? != site.font + 0x80
        || [0, 1, 2]
            .into_iter()
            .any(|i| rd(ram, 0x1d55c0 + 4 * i) != rd(ram, 0x1d55d4 + 8 * i))
    {
        return None;
    }
    let bytes = ram.get((slot + 0x88) as usize..(slot + 0x188) as usize)?;
    let raw = bytes.get(..bytes.iter().take(181).position(|&b| b == 0)?)?;
    if raw.is_empty() || raw.contains(&b'%') || raw.contains(&1) {
        return None;
    }
    let (b, n) = menu_sites::bank_for_get(ram, site.get)?;
    let rows = ram.get(b as usize..(b + 16 * n) as usize)?;
    if !rows.chunks_exact(16).any(|r| {
        if !matches!(rd(r, 4), Some(0x11ba | 0x1879)) {
            return false;
        }
        let p = rd(r, 0).unwrap_or_default() as usize;
        (0x100000..0x2000000).contains(&p)
            && ram.get(p..p + raw.len()) == Some(raw)
            && ram.get(p + raw.len()) == Some(&0)
    }) {
        return None;
    }
    let text = orbit_notices::decode(raw, false)?;
    STEP.with_borrow_mut(|s| {
        let field = s.field?;
        if s.tip.is_some() || s.notice.is_some() || s.arena.is_some() {
            return None;
        }
        s.notice = Some(Art::Award(text));
        Some(field)
    })
}

pub(super) fn register(rows: &mut Vec<Row>) {
    // Veldin already has C08's identical key. The join extends that
    // predicate, without creating a second claim on the same entry.
    for s in SITES.iter().filter(|s| s.level != 1) {
        rows.push(Row {
            entry: s.paint.0,
            len: s.paint.1,
            hash: s.paint.2,
            from: Some(s.caller.0 + 0x7c),
            kind: "orbit-tier",
            owned: super::awards::other,
            logic: None,
        });
    }
}

// SCES-52456 overlay records. Word hash includes jr ra and its delay slot.
pub(super) const SITES: &[Tier] = &[
    Tier {
        level: 1,
        caller: Span(0x4cf120, 0xb0, 0xd2f34673c66419cc),
        paint: Span(0x4ceae0, 0x634, 0x5b09eba5ea55ef31),
        get: 0x41a878,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c5540,
    },
    Tier {
        level: 2,
        caller: Span(0x4a5678, 0xb0, 0xdd4cbd0fd21b2d2c),
        paint: Span(0x4a5038, 0x634, 0xc31ee963e30b52c7),
        get: 0x3f34d0,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c3100,
    },
    Tier {
        level: 3,
        caller: Span(0x4bcb08, 0xb0, 0xc0c83c66817663ac),
        paint: Span(0x4bc4c8, 0x634, 0x42ff88137a60d413),
        get: 0x407d28,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c4900,
    },
    Tier {
        level: 4,
        caller: Span(0x4df230, 0xb0, 0xe977612f8e8a2da4),
        paint: Span(0x4debf0, 0x634, 0xa15e5fa3e081a263),
        get: 0x42b600,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c5e80,
    },
    Tier {
        level: 5,
        caller: Span(0x4c85c0, 0xb0, 0x77d8bf8d2bf9a8ac),
        paint: Span(0x4c7f80, 0x634, 0x26e01db86a277c49),
        get: 0x414660,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c7f00,
    },
    Tier {
        level: 6,
        caller: Span(0x4b28d8, 0xb0, 0x9e0ab8871d3c8b6c),
        paint: Span(0x4b2298, 0x634, 0x87071dbb7982a15b),
        get: 0x3ff338,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c3780,
    },
    Tier {
        level: 7,
        caller: Span(0x4cdec8, 0xb0, 0xdcc2cc75300dbd84),
        paint: Span(0x4cd888, 0x634, 0x4b93ee3e57bd0d49),
        get: 0x41b118,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c7200,
    },
    Tier {
        level: 8,
        caller: Span(0x4b14e0, 0xb0, 0x19de24c2350fed4c),
        paint: Span(0x4b0ea0, 0x634, 0xafb48043ad3af011),
        get: 0x3fe098,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c4e40,
    },
    Tier {
        level: 9,
        caller: Span(0x4e9200, 0xb0, 0xf3bcd102ec2f3fbc),
        paint: Span(0x4e8bc0, 0x634, 0xffca9c1302903c4f),
        get: 0x433cc8,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c5d80,
    },
    Tier {
        level: 10,
        caller: Span(0x4b2328, 0xb0, 0x4135c47aa5204b0c),
        paint: Span(0x4b1ce8, 0x634, 0xd543fc4e8c040215),
        get: 0x3fdf48,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c3780,
    },
    Tier {
        level: 11,
        caller: Span(0x4a52a0, 0xb0, 0xbe62db0a8799cdcc),
        paint: Span(0x4a4c60, 0x634, 0xf5b7097a96ceaf37),
        get: 0x3f41c0,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c8500,
    },
    Tier {
        level: 12,
        caller: Span(0x4d0868, 0xb0, 0x37fbed7fe33847b4),
        paint: Span(0x4d0228, 0x634, 0x1219063e6ffc55c7),
        get: 0x41c310,
        heap: 0x1d6818,
        font_ptr: 0x1d6540,
        font: 0x2c5580,
    },
    Tier {
        level: 13,
        caller: Span(0x4af0c0, 0xb0, 0x0d4752e89a7a1a5c),
        paint: Span(0x4aea80, 0x634, 0x3455464ee5a226e7),
        get: 0x3fbf48,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c3e80,
    },
    Tier {
        level: 14,
        caller: Span(0x4b9af8, 0xb0, 0xe16c594d3e03ce2c),
        paint: Span(0x4b94b8, 0x634, 0xcfebaaf03af6fa89),
        get: 0x405438,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c7240,
    },
    Tier {
        level: 16,
        caller: Span(0x4e08b0, 0xb0, 0xbfc18c97fa116d54),
        paint: Span(0x4e0270, 0x634, 0xa596ec5273c88485),
        get: 0x42a518,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2d0fc0,
    },
    Tier {
        level: 17,
        caller: Span(0x4a8228, 0xb0, 0x10abd692a3a30bec),
        paint: Span(0x4a7be8, 0x634, 0xaf65b3868b425963),
        get: 0x3f6058,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2ccec0,
    },
    Tier {
        level: 18,
        caller: Span(0x4e1f00, 0xb0, 0xbca121f20d6364cc),
        paint: Span(0x4e18c0, 0x634, 0x27c283b10a2d76cd),
        get: 0x42dd50,
        heap: 0x1d6818,
        font_ptr: 0x1d6540,
        font: 0x2c5e40,
    },
    Tier {
        level: 19,
        caller: Span(0x4c3c68, 0xb0, 0xecd3b22267738fb4),
        paint: Span(0x4c3628, 0x634, 0xbe0fa14e1785c84f),
        get: 0x40fcd0,
        heap: 0x1d6808,
        font_ptr: 0x1d6530,
        font: 0x2c7f80,
    },
    Tier {
        level: 20,
        caller: Span(0x4ef168, 0xb0, 0xab2741aace480864),
        paint: Span(0x4eeb28, 0x634, 0x5c4b4ec00f15cda1),
        get: 0x4391f8,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2cf240,
    },
    Tier {
        level: 21,
        caller: Span(0x4a5f58, 0xb0, 0x3fe40024e68d2e9c),
        paint: Span(0x4a5918, 0x634, 0x9d42c91131071bdd),
        get: 0x3f3448,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2ce0c0,
    },
    Tier {
        level: 22,
        caller: Span(0x4d5e38, 0xb0, 0x1f9e7fc01afeb22c),
        paint: Span(0x4d57f8, 0x634, 0xa42a96e96c80db2b),
        get: 0x420030,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c7000,
    },
    Tier {
        level: 23,
        caller: Span(0x4b0a48, 0xb0, 0x5bb654077e0c78ac),
        paint: Span(0x4b0408, 0x634, 0x8102fc2ea69a6131),
        get: 0x3fd6b0,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c6680,
    },
    Tier {
        level: 24,
        caller: Span(0x4b3f90, 0xb0, 0x4edb58b81bddaa84),
        paint: Span(0x4b3950, 0x634, 0xa2639275fce60a8b),
        get: 0x402bc8,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c3500,
    },
    Tier {
        level: 26,
        caller: Span(0x4d80b8, 0xb0, 0x70314346a17adb6c),
        paint: Span(0x4d7a78, 0x634, 0x7c0e46a841ab7105),
        get: 0x424948,
        heap: 0x1d6818,
        font_ptr: 0x1d6540,
        font: 0x2c5440,
    },
    Tier {
        level: 27,
        caller: Span(0x4a55d0, 0xb0, 0x45fc5626be612bb4),
        paint: Span(0x4a4f90, 0x634, 0x6ef7e85534df91a3),
        get: 0x3f3f08,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c7e40,
    },
    Tier {
        level: 28,
        caller: Span(0x496e58, 0xb0, 0xfdf81d364bd2566c),
        paint: Span(0x496818, 0x634, 0x7b45a5cbff84b735),
        get: 0x3e6b18,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c28c0,
    },
    Tier {
        level: 29,
        caller: Span(0x4da870, 0xb0, 0xda9dd3c0f3734f44),
        paint: Span(0x4da230, 0x634, 0x6c6397951f67c5b7),
        get: 0x427250,
        heap: 0x1d6818,
        font_ptr: 0x1d6540,
        font: 0x2c5740,
    },
    Tier {
        level: 30,
        caller: Span(0x49cc80, 0xb0, 0x979a7317355cdb4c),
        paint: Span(0x49c640, 0x634, 0x737aa0c8937611ff),
        get: 0x3ee348,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c3dc0,
    },
    Tier {
        level: 31,
        caller: Span(0x49c120, 0xb0, 0x919f1b0f95a073bc),
        paint: Span(0x49bae0, 0x634, 0x45a15d67cf7ed57f),
        get: 0x3f2708,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c5540,
    },
    Tier {
        level: 32,
        caller: Span(0x4a5610, 0xb0, 0xcd27e0329afb7494),
        paint: Span(0x4a4fd0, 0x634, 0x0e72bf77c2f2e3f7),
        get: 0x3faf88,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c5dc0,
    },
    Tier {
        level: 33,
        caller: Span(0x49dc58, 0xb0, 0xa95f5acd08103e1c),
        paint: Span(0x49d618, 0x634, 0x4800317c6ae3c465),
        get: 0x3f3340,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c52c0,
    },
    Tier {
        level: 34,
        caller: Span(0x4a31c0, 0xb0, 0xb6962dcb1ced6f4c),
        paint: Span(0x4a2b80, 0x634, 0xb81ccf4aff2ee641),
        get: 0x3f4ab0,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c5a40,
    },
    Tier {
        level: 35,
        caller: Span(0x49d300, 0xb0, 0x12f591643bba924c),
        paint: Span(0x49ccc0, 0x634, 0x023ac6961cea32c1),
        get: 0x3f3ab0,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c5b00,
    },
    Tier {
        level: 36,
        caller: Span(0x4a2ee0, 0xb0, 0x3406b470d86b751c),
        paint: Span(0x4a28a0, 0x634, 0xa9b47bb0cb7ed9ff),
        get: 0x3f94c8,
        heap: 0x1d67c8,
        font_ptr: 0x1d64f0,
        font: 0x2c5cc0,
    },
];
