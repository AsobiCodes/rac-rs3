//! Dialogue, radio and loading emblem. TEX0 is the return of 4055a0,
//! passed as the second doubleword above the register arguments to 4075d8.
use super::{
    instruments::{Batch, ink, size},
    rd,
};
use ee_oracle::cpu::Cpu;
use rac_engine::ui::{accents::Accent, sampled_art};
use std::sync::Arc;

pub(super) struct Source {
    tex: u64,
    rect: [f32; 4],
    tint: rac_engine::ui::prim::Rgba,
    src: [u32; 2],
    plain: bool,
}
pub(super) fn read(c: &Cpu, b: &mut Batch, role: super::owners::Role) -> Option<()> {
    let r = &c.mem.ram;
    let [w, h] = size(r)?;
    let sp = c.g(29) as u32 & 0x1ff_ffff;
    let tex = rd(r, sp + 8)? as u64 | (rd(r, sp + 12)? as u64) << 32;
    let [x, y, dx, dy] = [4, 5, 6, 7].map(|i| c.g(i) as i32 as f32);
    let src = [c.g(10) as u32, c.g(11) as u32];
    let tint = ink(rd(r, sp)?);
    let extent = match role {
        super::owners::Role::Cover => src == [256, 256],
        super::owners::Role::Emblem => matches!(src, [64, 64] | [32, 32]),
        _ => src == [64, 64],
    };
    if c.g(8) != 0
        || c.g(9) != 0
        || !extent
        || dx <= 0.
        || dy <= 0.
        || dx > w
        || dy > h
        || tint.a == 0
        || b.portraits.len() >= 16
    {
        return None;
    }
    if role == super::owners::Role::Portrait
        && let Some(img) = super::art::radio(r,c.g(31) as u32,tex) {
        let id = 0xc840 + b.front.len() as u32;
        b.images.source(id,img);
        b.front.push(Accent::Portrait { rect: [x/w,y/h,dx/w,dy/h], id, tint });
        if rac_engine::draw_gate::diagnostic() { eprintln!("radio46 pic={} source=live", b.pic); }
        return Some(());
    }
    b.portraits.push(Source {
        tex,
        rect: [x / w, y / h, dx / w, dy / h],
        tint,
        src,
        plain: role != super::owners::Role::Portrait,
    });
    Some(())
}
pub(super) fn resolve(b: &mut Batch, vram: &[u8]) {
    for (i, p) in b.portraits.drain(..).enumerate() {
        let Some(img) = sampled_art::indexed(vram, p.tex, p.src) else {
            if rac_engine::draw_gate::diagnostic() {
                eprintln!("ui-unowned field={} class=portrait tex={:x}", b.pic, p.tex);
            }
            continue;
        };
        let id = 0xc800 + i as u32;
        b.images.source(id, Arc::new(img));
        if p.plain {
            b.hud.symbols.push(rac_engine::ui::instruments::Mark {
                image: Some(id),
                rect: p.rect,
                ink: p.tint,
                angle: 0.,
            });
        } else {
            b.front.push(Accent::Portrait {
                rect: p.rect,
                id,
                tint: p.tint,
            });
        }
    }
}
