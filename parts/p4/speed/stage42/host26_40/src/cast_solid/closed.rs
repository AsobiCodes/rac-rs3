//! Only for certified live actor ranges. The ordinary moving_solid entry
//! also shades fixed attachments and the world and must keep moving_pixel.

pub(crate) const ENTRY: &str = "moving_closed";
pub(crate) const SHADER: &str = "
@fragment fn moving_closed(v:Out)->Winner{return encode(v);}
";

pub(crate) fn enabled() -> bool {
    crate::programs::geology::tuned("cast_closed", 0.) > 0.5
        && ["RAC_WGSL_DIR", "RAC_E28_TAP"].iter().all(|k| std::env::var_os(k).is_none())
}

// visibility.wgsl: moving_cut cannot reject an unmarked page. With bit
// 128 clear neither moving_pixel branch applies. With both bits set the
// first branch returns before the legacy UV edit. Exclude every style
// that can edit packing or discard there (including the Bayer band).
pub(crate) fn accepts(flags: u32) -> bool {
    if flags & 0x0400_0000 != 0 { return false; }
    flags & 128 == 0 || (flags & 0x1080 == 0x1080
        && !matches!((flags >> 16) & 63, 31..=39 | 48 | 49 | 52))
}
