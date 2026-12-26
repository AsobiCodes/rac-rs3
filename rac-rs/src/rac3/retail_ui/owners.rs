//! Matched PAL consumers. Never treat a registered reader as a successful read.
use super::{
    bound,
    instruments::{self, Batch, ink, size},
    owner_sites, rd,
};
use ee_oracle::cpu::Cpu;
use rac_engine::{
    retail_layer::picture_calls::{self, Submission},
    ui::{accents::Accent, instruments::Mark},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Role {
    Unknown,
    Wash,
    Wheel,
    Meter,
    Panel,
    Map,
    Trim,
    Vendor,
    Portrait,
    Roll,
    Fade,
    Graphic,
    Projection,
    Spinner,
    WheelIcon,
    Xp,
    Bracket,
    Radar,
    Local,
    Counter,
    ExtraIcon,
    CounterIcon,
    Feedback,
    Viewport,
    Results,
    Cover,
    Emblem,
}
use Role::*;

fn identify(c: &Cpu, lv: u32) -> Option<Role> {
    let ra = c.g(31) as u32;
    let sites = owner_sites::SITES;
    let i = sites.binary_search_by_key(&(lv, ra), |s| (s.0, s.1)).ok()?;
    let (_, _, hash, role) = sites[i];
    (ee_oracle::rec::hash(&c.mem, ra.checked_sub(32)?, ra) == hash).then_some(role)
}

fn wheel(c: &Cpu, b: &mut Batch, lv: u32, wrapped: bool) -> Option<()> {
    let r = &c.mem.ram;
    let &(_, base, pass, draw, alternate) = owner_sites::BANKS.iter().find(|row| row.0 == lv)?;
    if wrapped {
        // 4cbf54 saves the return from the icon wrapper, before 4cc028.
        let sp = c.g(29) as u32 & 0x01ff_ffff;
        if !matches!(
            rd(r, sp + 0x18)?.wrapping_sub(pass),
            0x388 | 0x390 | 0x420 | 0x378
        ) {
            return None;
        }
    }
    let paint = rd(r, base + 0x18)?;
    if paint != draw && paint != alternate {
        return None;
    }
    if paint == draw && rd(r, base + 0x14)? != draw - 0x9e0 {
        return None;
    }
    if paint == alternate && rd(r, base + 0x14)? != alternate - 0x4e8 {
        return None;
    }
    if !b.wheel_bound {
        b.wheel_bound = crate::orbit::wheel_ready(r, base, b.pic.checked_sub(1)?);
    }
    b.wheel_bound.then_some(())
}

fn picture(c: &Cpu, pic: u64, role: Role) -> Option<()> {
    let r = &c.mem.ram;
    let a = |i| c.g(i) as u32;
    let sp = a(29) & 0x01ff_ffff;
    let textured = matches!(role, Projection | Feedback);
    let (x, y, right, bottom, colour, texture) = if textured {
        let t = rd(r, sp + 8)? as u64 | (rd(r, sp + 12)? as u64) << 32;
        // Never authorize the snapshot sampler even on a projection callback.
        if t & 0x3_ffff_ffff == 0x2_a802_1e00 {
            return None;
        }
        (
            a(4),
            a(5),
            a(4).wrapping_add(a(6)),
            a(5).wrapping_add(a(7)),
            rd(r, sp)?,
            t,
        )
    } else {
        // Only the camera compositor has a partial width. The band
        // compositor can submit one horizontal region at a time.
        let w = rd(r, 0x1d4bc0)?;
        let h = rd(r, 0x1d4bc4)?;
        if a(6) >= a(7) || a(7) > w || a(4) >= a(5) || a(5) > h {
            return None;
        }
        if role == Fade && (a(4) != 0 || a(5) != h) {
            return None;
        }
        if role == Viewport {
            if a(8) != 0x80000000 || w != 512 {
                return None;
            }
        } else if a(6) != 0 || a(7) != w {
            return None;
        }
        (a(6), a(4), a(7), a(5), a(8), 0)
    };
    let fixed = |p: u32, ofs: u32| p.wrapping_mul(16).wrapping_add(ofs).wrapping_sub(8) as u16;
    let ox = rd(r, 0x1d4bd0)?;
    let oy = rd(r, 0x1d4bd4)?;
    picture_calls::record(
        pic,
        Submission {
            prim: if textured { 0x154 } else { 0x144 },
            texture,
            colour: colour.to_le_bytes(),
            corners: [
                fixed(x, ox),
                fixed(y, oy),
                fixed(right, ox),
                fixed(bottom, oy),
            ],
        },
    )
    .then_some(())
}

fn icon(c: &Cpu, b: &mut Batch, table: u32) -> Option<()> {
    let r = &c.mem.ram;
    let [w, h] = size(r)?;
    let [x, y, dx, dy] = [5, 6, 7, 8].map(|i| c.g(i) as i32 as f32);
    if dx <= 0. || dy <= 0. || dx > w || dy > h {
        return None;
    }
    let ix = c.g(4) as u32;
    if ix >= 4096 {
        return None;
    }
    let mut m = Mark {
        rect: [x / w, y / h, dx / w, dy / h],
        ink: ink(rd(r, c.g(9) as u32 & 0x1ff_ffff)?),
        angle: 0.,
        image: None,
    };
    b.images.add(r, table, ix, 0xd000 + ix, &mut m)?;
    b.hud.symbols.push(m);
    Some(())
}

fn local(c: &Cpu, b: &mut Batch) -> Option<()> {
    let r = &c.mem.ram;
    let [w, h] = size(r)?;
    let [x, y, dx, dy] = [4, 5, 6, 7].map(|i| c.g(i) as i32 as f32);
    if !(1.0..=64.).contains(&dx) || !(1.0..=64.).contains(&dy) {
        return None;
    }
    let colour = rd(r, c.g(29) as u32 & 0x1ff_ffff)?;
    b.hud.contacts.push(super::instruments::contact([x / w, y / h, dx / w, dy / h], colour, false));
    Some(())
}

fn counter(c: &Cpu, b: &mut Batch) -> Option<()> {
    let [w, h] = size(&c.mem.ram)?;
    let x = f32::from_bits(c.f[12]) / w;
    let y = f32::from_bits(c.f[13]) / h;
    if ![x, y].iter().all(|n| (-0.2..=1.2).contains(n)) {
        return None;
    }
    let alpha = ink(c.g(5) as u32).a as f32 / 255.;
    b.accents.push(Accent::Socket {
        at: [x, y],
        radius: 0.051,
        edge: c.g(31) == 0x309aec,
        alpha,
    });
    Some(())
}

pub(super) fn dispatch(c: &Cpu, pic: u64, kind: &str, lv: u32) -> Option<bool> {
    let ra = c.g(31) as u32;
    let diagnostic = rac_engine::draw_gate::diagnostic();
    let role = if kind == "graphic" {
        Graphic
    } else {
        identify(c, lv).unwrap_or(Unknown)
    };
    if role == Graphic && kind == "graphic" {
        let v = c.g(4) as u32;
        // The parent submitted values, not just an ID. Check the current
        // live child vector, never a pointer cached from an earlier field.
        if let Some(Some(owner)) = instruments::with(pic, |b| {
            b.children
                .iter()
                .rev()
                .find_map(|&(p, name)| (v == p).then_some(name))
        }) {
            if diagnostic {
                eprintln!(
                    "ui-owner field={pic} overlay={lv} class=graphic caller={ra:x} widget={v:x} owner={owner} status=parent-sampled"
                );
            }
            return Some(true);
        }
    }
    if role == Graphic && kind == "graphic" && !diagnostic {
        let v = c.g(4) as u32;
        if !matches!(rd(&c.mem.ram, v.checked_add(64)?), Some(0x76..=0x7d)) {
            return None;
        }
    }
    let captured = match role {
        Wash | Projection | Feedback | Viewport => picture(c, pic, role).map(|_| false),
        Fade => picture(c, pic, role).map(|_| false),
        Radar | Xp | Meter | Map => instruments::capture(c, pic, kind, lv),
        Panel | Roll | Vendor => None, // consumed at parent. Never claim a sampled leaf.
        Unknown => None,
        _ => instruments::with(pic, |b| {
            let &(_, paint, table, ..) = bound::BIND.iter().find(|row| row.0 == lv)?;
            match role {
                Bracket => {
                    let &(_, _, pass, _, _) = owner_sites::BANKS.iter().find(|row| row.0 == lv)?;
                    let saved = rd(&c.mem.ram, c.g(29) as u32 & 0x1ff_ffff)?;
                    let site = saved.checked_sub(8)?;
                    if !(0x180..=0x418).contains(&saved.wrapping_sub(pass))
                        || rd(&c.mem.ram, site)? != (0x0c000000 | ((ra - 0x80) >> 2))
                    {
                        return None;
                    }
                    wheel(c, b, lv, false)?;
                }
                Wheel | WheelIcon => wheel(c, b, lv, role == WheelIcon)?,
                Local => local(c, b)?,
                Counter => counter(c, b)?,
                ExtraIcon | CounterIcon => icon(c, b, table)?,
                Portrait | Emblem | Cover => super::portraits::read(c, b, role)?,
                Spinner => super::results::spinner(c, b)?,
                Results => super::results::plate(c, b, kind == "quad")?,
                Graphic if kind == "graphic" => super::late::graphic(c, b, paint)?,
                Trim => super::late::trim(c, b)?,
                _ => return None,
            }
            Some(true)
        })?,
    };
    if diagnostic {
        let status = match captured {
            Some(false) => "picture",
            Some(true) => "sampled",
            None if matches!(role, Panel | Roll | Vendor | Bracket | Meter | Graphic) => {
                "parent-check"
            }
            None => "unresolved",
        };
        eprintln!(
            "ui-owner field={pic} overlay={lv} class={kind} caller={ra:x} role={role:?} status={status}"
        );
    }
    captured
}

pub(super) fn screen(c: &Cpu, pic: u64, kind: &str, from: Option<u32>) {
    if let Some(site) = owner_sites::screen(kind, c.pc, c.g(31) as u32, from) {
        super::screens::observe(c, pic, site);
    }
}

pub(super) fn letter(c: &Cpu, pic: u64, lv: u32) -> bool {
    let ra = c.g(31) as u32;
    super::screens::letter(c, pic, owner_sites::notice(lv, ra))
}
