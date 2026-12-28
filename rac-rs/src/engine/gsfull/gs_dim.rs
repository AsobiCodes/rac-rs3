//! [R3] The shown buffer's own life in an overlay field: a picture the game holds and a fade it draws straight into it.
//!
//! The overlay (gs_overlay.rs) is the buffer the game draws the HUD and the effects into (R&C3: FBP 0x1e00). The PS2 does not show
//! that buffer: at the start of the NEXT field the game copies it, stretched, into the shown one (FBP 0x0; a full-screen textured
//! draw, TEX0 0xea8021e00, ALPHA 0x80000000a8) [C: run x10_17px, RAC_GSPIX 100,100]. The window shows the overlay one field early,
//! which is the same picture as long as every field is copied.
//!
//! After a death R&C3 stops copying. For each field of the fade it draws
//!   1. into the SHOWN buffer an untextured black sprite, ALPHA 0x8000000044 = (Cs - Cd) As + Cd, vertex alpha 10, 11, 12, 13, 15 ...
//!      rising field by field: the picture last copied stays and gets darker and darker;
//!   2. into the overlay's buffer an opaque black sprite with depth writes (TEST 0x30000, z 0): a clear of a buffer nobody sees.
//! No world is sent in those fields, so every draw is of the HUD class: the overlay took 2 for an opaque black HUD picture and the
//! native window cut to black at once, where the PS2 dims over about half a second [C: runs x10_17fn / x10_17fg, fields 262..290].
//!
//! With the switch on (`set_on`, a pack's choice; off for every other game) the overlay follows the shown buffer:
//!   - a COPY (a wide textured draw from the overlay's buffer into another one) names the shown buffer and ends a fade;
//!   - a FADE (an untextured black blended draw over the whole shown buffer, which is not the overlay's) darkens what is shown:
//!     keep x (1 - As), cumulative until the next copy;
//!   - at the field's present, while a fade is on and no copy came this field, the picture is the one of the last field before the
//!     fade (the held picture, as the PS2's shown buffer holds it; the native world under it keeps running), darkened by the fade:
//!     colour x keep, see-through share x keep. A fade drawn after a copy darkens the field's own picture.
//! The copy is NOT one prim: 16 sprites 32 pixels wide, each the picture's full height [C: run b10_17pl, RAC_GS_PRIMLOG=1e00].
//! Build 10 asked for a prim over the whole picture, never saw a copy and so never a fade (the window still cut to black). A prim
//! counts when it is as TALL as the picture; a fade cut into pieces (two triangles, strips) counts once per field and alpha.
//! `RAC_DIM=0` switches it off (find-out); `RAC_DIMLOG=1` prints a line per field while a fade is on.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(false);

/// A pack switches the held / fading picture on (R&C3).
pub fn set_on(on: bool) {
    ON.store(on && std::env::var_os("RAC_DIM").map_or(true, |v| v != "0"), Relaxed);
}

pub(super) fn on() -> bool {
    ON.load(Relaxed)
}

fn log() -> bool {
    static L: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *L.get_or_init(|| std::env::var_os("RAC_DIMLOG").is_some())
}

/// Fields a picture is held at most: a fade whose end is never seen (no copy comes back) gives the picture up instead of
/// keeping the window frozen (30 s of PAL fields; a death fade and its reload take a second or two).
const HOLD_MAX: u32 = 1500;

/// One prim as the shown buffer sees it (gs_overlay.rs `dim_note`).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Draw {
    pub textured: bool,
    /// ABE and the ALPHA register.
    pub blend: bool,
    pub alpha: u64,
    /// The texture's and the frame's base (blocks).
    pub tbp: u32,
    pub fbp: u32,
    /// The prim's box is as tall as the shown picture (3/4 of its rows; any width: the copy comes in strips).
    pub tall: bool,
    /// The colour of a flat prim (its last vertex).
    pub rgba: [u8; 4],
}

/// The last picture presented without a hold.
#[derive(Default)]
struct Held {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
    depth: Vec<f32>,
    // Stored with this picture so a switch change cannot reinterpret it.
    depth_len: Option<usize>,
    no_world: bool,
}

/// The shown buffer's state across fields (`GsOvl::dim`).
#[derive(Default)]
pub(super) struct Dim {
    /// The buffer the copies go into and the one they come from (blocks; None until the first copy).
    shown: Option<u32>,
    src: Option<u32>,
    /// A copy came in this field.
    copied: bool,
    /// The share of the shown picture the fades since the last copy took away (0 = none, 1 = black).
    dark: f32,
    /// The alpha of this field's last fade prim: the pieces of one fade (two triangles, strips) fade once.
    tri: Option<u8>,
    last: Held,
    /// Fields the picture has been held.
    held: u32,
}

impl Dim {
    /// A prim of an overlay field; `target`: the overlay's buffer of this field or, before its first HUD draw, last field's.
    pub(super) fn note(&mut self, d: &Draw, target: Option<u32>) {
        if !d.tall {
            return;
        }
        let src = target.or(self.src);
        self.src = src;
        if d.textured {
            if src == Some(d.tbp) && d.fbp != d.tbp {
                // The copy. Cs x FIX (ALPHA 0xa8) with a FIX under 0x80 is a darker copy.
                let keep = if d.blend && d.alpha & 0xff == 0xa8 { ((d.alpha >> 32 & 0xff) as f32 / 128.0).min(1.0) } else { 1.0 };
                (self.copied, self.dark, self.shown, self.tri) = (true, 1.0 - keep, Some(d.fbp), None);
            }
            return;
        }
        if !d.blend || d.alpha & 0xff != 0x44 || d.rgba[..3] != [0; 3] || self.shown != Some(d.fbp) || src == Some(d.fbp) {
            return;
        }
        if self.tri.replace(d.rgba[3]) == Some(d.rgba[3]) {
            return; // another piece of the same fade
        }
        let a = (d.rgba[3] as f32 / 128.0).min(1.0);
        self.dark = 1.0 - (1.0 - self.dark) * (1.0 - a);
    }

    /// The field's overlay picture (size, premultiplied rgb + cover alpha, depth, the "no world" flag) as read from the overlay;
    /// `target`: the overlay's buffer of this field. Held and darkened in place while a fade is on.
    pub(super) fn present(&mut self, (w, h): (&mut u32, &mut u32), rgba: &mut Vec<u8>, depth: &mut Vec<f32>, no_world: &mut bool, target: Option<u32>) {
        if target.is_some() && target == self.shown {
            self.dark = 0.0; // the game draws straight into the shown buffer: nothing is held
        }
        let hold = self.dark > 0.0 && !self.copied && !self.last.rgba.is_empty();
        if log() && (self.dark > 0.0 || self.shown.is_none() || target == self.shown) {
            eprintln!("gs_dim: target {target:x?} shown {:x?} src {:x?} dark {:.3} copied {} hold {hold} held {}", self.shown, self.src, self.dark, self.copied, self.held);
        }
        self.held = if hold { self.held + 1 } else { 0 };
        if self.held > HOLD_MAX {
            eprintln!("gs_dim: a fade held the picture for {HOLD_MAX} fields with no copy: given up");
            (self.dark, self.held) = (0.0, 0);
        }
        if hold && self.dark > 0.0 {
            let l = &self.last;
            (*w, *h, *no_world) = (l.w, l.h, l.no_world);
            rgba.clone_from(&l.rgba);
            // This branch always reaches the zero fill below. Preserve
            // the actual plane length even across a change of resolution.
            if let Some(len) = l.depth_len {
                depth.resize(len, 0.0);
            } else {
                depth.clone_from(&l.depth);
            }
        } else {
            let l = &mut self.last;
            (l.w, l.h, l.no_world) = (*w, *h, *no_world);
            l.rgba.clone_from(rgba);
            if crate::devtune::f32("dim_plane", 0.) > 0.5 {
                l.depth.clear();
                l.depth_len = Some(depth.len());
            } else {
                l.depth.clone_from(depth);
                l.depth_len = None;
            }
        }
        if self.dark > 0.0 {
            darken(rgba, self.dark);
            if hold || self.dark >= 0.98 {
                // The fade lies over everything: an effect pixel of the held picture that was behind a native model would leave
                // that model undimmed (level 35: a barrel on the black frames of the scene change, runs l35b_n / l35b_e).
                depth.fill(0.0);
            }
        }
        (self.copied, self.tri) = (false, None);
    }
}

/// Black over the picture with the share `dark`: premultiplied colour and see-through share (255 - alpha) x (1 - dark).
fn darken(rgba: &mut [u8], dark: f32) {
    let k = ((1.0 - dark).clamp(0.0, 1.0) * 256.0).round() as u32;
    for p in rgba.chunks_exact_mut(4) {
        for c in &mut p[..3] {
            *c = ((*c as u32 * k + 128) >> 8) as u8;
        }
        p[3] = 255 - (((255 - p[3]) as u32 * k + 128) >> 8) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: u32 = 0x1e00;
    const COPY: Draw = Draw { textured: true, blend: true, alpha: 0x80_0000_00a8, tbp: SRC, fbp: 0, tall: true, rgba: [0; 4] };

    fn fade(a: u8) -> Draw {
        Draw { textured: false, blend: true, alpha: 0x80_0000_0044, tbp: 0, fbp: 0, tall: true, rgba: [0, 0, 0, a] }
    }

    /// One field: the draws, then the present of a one-pixel picture (rgb `v`, see-through). Returns the pixel and the flag.
    fn field(d: &mut Dim, draws: &[Draw], v: u8, no_world: bool) -> ([u8; 4], bool) {
        for x in draws {
            d.note(x, Some(SRC));
        }
        let (mut w, mut h, mut rgba, mut depth, mut nw) = (1, 1, vec![v, v, v, 0], vec![0.0], no_world);
        d.present((&mut w, &mut h), &mut rgba, &mut depth, &mut nw, Some(SRC));
        ([rgba[0], rgba[1], rgba[2], rgba[3]], nw)
    }

    #[test]
    fn a_copied_field_is_shown_as_it_is() {
        let mut d = Dim::default();
        assert_eq!(field(&mut d, &[COPY], 200, false), ([200, 200, 200, 0], false));
        assert_eq!(field(&mut d, &[], 100, true), ([100, 100, 100, 0], true), "no copy and no fade: the field's own picture");
    }

    #[test]
    fn a_fade_without_a_copy_holds_the_last_picture_and_darkens_it_field_by_field() {
        let mut d = Dim::default();
        field(&mut d, &[COPY], 200, false);
        // The fade fields' own picture is the black clear of a world-less field: not shown.
        assert_eq!(field(&mut d, &[fade(64)], 0, true), ([100, 100, 100, 127], false));
        assert_eq!(field(&mut d, &[fade(64)], 0, true), ([50, 50, 50, 191], false));
        assert_eq!(field(&mut d, &[fade(128)], 0, true), ([0, 0, 0, 255], false));
        assert_eq!(field(&mut d, &[], 0, true), ([0, 0, 0, 255], false), "black stays until the next copy");
        assert_eq!(field(&mut d, &[COPY], 80, false), ([80, 80, 80, 0], false), "a copy ends the fade");
    }

    #[test]
    fn a_held_fade_lies_in_front_of_the_native_scene() {
        let mut d = Dim::default();
        let run = |d: &mut Dim, draws: &[Draw]| {
            draws.iter().for_each(|x| d.note(x, Some(SRC)));
            let (mut w, mut h, mut rgba, mut depth, mut nw) = (1, 1, vec![9, 9, 9, 0], vec![0.5], false);
            d.present((&mut w, &mut h), &mut rgba, &mut depth, &mut nw, Some(SRC));
            depth[0]
        };
        assert_eq!(run(&mut d, &[COPY]), 0.5, "a field with a copy keeps its effect depth");
        assert_eq!(run(&mut d, &[fade(64)]), 0.0, "held and darkened: in front");
    }

    #[test]
    fn a_fade_after_a_copy_darkens_the_fields_own_picture() {
        let mut d = Dim::default();
        field(&mut d, &[COPY], 200, false);
        assert_eq!(field(&mut d, &[COPY, fade(64)], 100, false), ([50, 50, 50, 127], false));
        assert_eq!(field(&mut d, &[COPY], 100, false), ([100, 100, 100, 0], false));
    }

    #[test]
    fn only_a_black_blend_over_the_whole_shown_buffer_is_a_fade() {
        let mut d = Dim::default();
        field(&mut d, &[COPY], 200, false);
        let f = fade(64);
        let not = [
            Draw { tall: false, ..f },
            Draw { rgba: [9, 0, 0, 64], ..f },
            Draw { blend: false, ..f },
            Draw { alpha: 0x48, ..f },
            Draw { fbp: SRC, ..f },
            Draw { fbp: 0x3000, ..f },
        ];
        assert_eq!(field(&mut d, &not, 90, false), ([90, 90, 90, 0], false));
        // Before the first copy no buffer is known as the shown one.
        let mut d = Dim::default();
        assert_eq!(field(&mut d, &[f], 90, false), ([90, 90, 90, 0], false));
        // A copy from another buffer, or of a low part, is not the copy.
        field(&mut d, &[Draw { tbp: 0x2000, ..COPY }, Draw { tall: false, ..COPY }, f], 90, false);
        assert_eq!(d.shown, None);
    }

    #[test]
    fn a_copy_and_a_fade_in_strips_count_once_a_field() {
        let mut d = Dim::default();
        // R&C3's copy: 16 sprites 32 pixels wide.
        assert_eq!(field(&mut d, &[COPY; 16], 200, false), ([200, 200, 200, 0], false));
        assert_eq!(d.shown, Some(0));
        assert_eq!(field(&mut d, &[fade(64); 16], 0, true), ([100, 100, 100, 127], false));
        assert_eq!(field(&mut d, &[fade(64); 16], 0, true), ([50, 50, 50, 191], false), "the same alpha in the next field fades again");
        assert_eq!(field(&mut d, &[COPY; 16], 80, false), ([80, 80, 80, 0], false));
    }

    #[test]
    fn a_quad_of_two_triangles_fades_once_and_a_darker_copy_counts() {
        let mut d = Dim::default();
        field(&mut d, &[COPY], 200, false);
        let t = fade(64); // one triangle of a quad
        assert_eq!(field(&mut d, &[t, t], 0, true).0, [100, 100, 100, 127]);
        // Two fades in one field (two alphas), each of two pieces.
        let u = fade(32);
        assert_eq!(field(&mut d, &[t, t, u, u], 0, true).0, [38, 38, 38, 207]);
        assert_eq!(field(&mut d, &[Draw { alpha: 0x40_0000_00a8, ..COPY }], 200, false).0, [100, 100, 100, 127]);
    }

    #[test]
    fn drawing_into_the_shown_buffer_or_a_hold_without_end_gives_the_picture_up() {
        let mut d = Dim::default();
        field(&mut d, &[COPY], 200, false);
        field(&mut d, &[fade(64)], 0, true);
        // The HUD goes straight into the shown buffer now.
        let (mut w, mut h, mut rgba, mut depth, mut nw) = (1, 1, vec![70, 70, 70, 0], vec![0.0], false);
        d.present((&mut w, &mut h), &mut rgba, &mut depth, &mut nw, Some(0));
        assert_eq!(rgba, [70, 70, 70, 0]);
        let mut d = Dim::default();
        field(&mut d, &[COPY], 200, false);
        field(&mut d, &[fade(64)], 0, true);
        for _ in 0..HOLD_MAX {
            field(&mut d, &[], 0, true);
        }
        assert_eq!(field(&mut d, &[], 60, true), ([60, 60, 60, 0], true));
    }
}
