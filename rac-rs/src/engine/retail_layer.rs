//! Pack policy for a field. None leaves both GS paths untouched.
//! The picture allow-list belongs to the pack. Unknown direct geometry is UI.
pub mod census;
pub mod picture_calls;
use crate::gsfull::gs::Vtx;
use std::{
    collections::HashSet,
    sync::{Mutex, OnceLock},
};

#[derive(Clone, Copy, Debug)]
pub struct Policy {
    pub field: u64,
    /// This field belongs to a full-screen native page, including its backdrop.
    /// Continue DMA, register writes and texture uploads, but no retail raster.
    pub exclusive_page: bool,
    pub picture: fn(&Draw) -> Option<&'static str>,
    /// The pack can request source texture reads after this field has completed.
    pub needs_art: fn(u64) -> bool,
    pub source_art: fn(u64, &[u8]),
    pub restore: fn(u64, u64) -> bool,
}

/// Depth words from here on cannot be placed in the world (gs_layers.rs `layer_capture` "invalid-depth"): the plane of the glass.
pub const SCREEN_Z: u32 = 0x00ff_0000;

pub struct Draw {
    pub path: u8,
    pub program: u8,
    pub ty: u32,
    pub at: u64,
    pub frame: u64,
    pub texture: u64,
    pub blend: u64,
    pub colour: [u8; 4],
    pub uniform: bool,
    pub bounds: [i32; 4],
    pub world_layer: bool,
    /// Every vertex lies in the plane of the glass (depth word at the near end, where no world point can be): screen art, even
    /// when its depth test is on.
    pub screen_plane: bool,
}

pub fn leak(class: &'static str, caller: u64) {
    static SEEN: OnceLock<Mutex<HashSet<(&'static str, u64)>>> = OnceLock::new();
    if SEEN
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert((class, caller))
    {
        eprintln!("retail UI leak: class={class} caller={caller:#x}");
    }
}

impl Policy {
    /// What the pack knows the piece as (None: not a part of the scene), and its texture word.
    #[allow(clippy::too_many_arguments)]
    fn known(self, path: u8, program: u8, ty: u32, at: u64, vs: &[Vtx; 3], regs: &[u64], world_layer: bool) -> (Option<&'static str>, u64) {
        let ctx = ((at >> 9) & 1) as usize;
        let offset = regs[0x18 + ctx];
        let count = match ty {
            0 => 1,
            1 | 2 | 6 => 2,
            _ => 3,
        };
        let mut b = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for v in &vs[..count] {
            let x = (v.x as i32 - (offset & 0xffff) as i32) >> 4;
            let y = (v.y as i32 - ((offset >> 32) & 0xffff) as i32) >> 4;
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
        let d = Draw {
            path,
            program,
            ty,
            at,
            frame: regs[0x4c + ctx],
            texture: regs[6 + ctx],
            blend: regs[0x42 + ctx],
            colour: vs[0].rgba,
            uniform: vs[..count].iter().all(|v| v.rgba == vs[0].rgba),
            bounds: b,
            world_layer,
            screen_plane: vs[..count].iter().all(|v| v.z >= SCREEN_Z),
        };
        let taken = (self.picture)(&d).or_else(|| (path == 2 && ty == 4
            && picture_calls::allowed(self.field, at, d.texture, vs)).then_some("effect of the game's scene"));
        (taken, d.texture)
    }

    /// The rule alone, without the notes: the piece is a part of the scene (gsfull/gs/strip.rs).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn keeps(self, path: u8, program: u8, ty: u32, at: u64, vs: &[Vtx; 3], regs: &[u64], world_layer: bool) -> bool {
        self.known(path, program, ty, at, vs, regs, world_layer).0.is_some()
    }

    /// GIF has lost the EE return PC. Use the submitting path/program and
    /// material as the renderer caller, never the last PC of a different list.
    pub(crate) fn reject(
        self,
        path: u8,
        program: u8,
        ty: u32,
        at: u64,
        vs: &[Vtx; 3],
        regs: &[u64],
        world_layer: bool,
    ) -> bool {
        if path == 1 {
            return false;
        } // VU geometry and particle programs
        let (taken, texture) = self.known(path, program, ty, at, vs, regs, world_layer);
        let class = match (ty, at & 0x10 != 0) {
            (6, true) => "sprite",
            (6, false) => "rect",
            (0..=2, _) => "line",
            (_, true) => "textured",
            (_, false) => "solid",
        };
        let caller = ((path as u64) << 56)
            | ((program as u64) << 48)
            | ((at & 0x7ff) << 16)
            | if at & 0x10 == 0 {
                0
            } else {
                texture & 0x3fff
            };
        census::draw(self.field, class, caller, taken);
        if taken.is_some() {
            return false;
        }
        leak(class, caller);
        true
    }
}
