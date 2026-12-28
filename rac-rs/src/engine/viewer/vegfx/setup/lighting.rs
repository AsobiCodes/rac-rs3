//! Vegetation-only sun filter. Keep ordinary depth testing for cutouts.
//! The blade entry also shades opaque leaf clusters and never discards.
pub(super) fn adapt(src: &mut String, early: bool) {
    let mode = crate::devtune::f32("plant_light", 0.) as u32;
    let filter = match mode {
        1 => WEIGHTED,
        2 => FOUR,
        _ => return,
    };
    if std::env::var_os("RAC_WGSL_DIR").is_some() { return; }
    const ENTRY: &str = "@fragment fn fs_veg_blade(i: VegOut)";
    const HEADER: &str = "fn sun_pcf(uv: vec2<f32>, layer: i32, z: f32) -> f32 {";
    const STEP: &str = "let ts = 1.0 / u.sun_bias.w;";
    let Some((_, tail)) = src.split_once(ENTRY) else { return };
    let Some((blade, _)) = tail.split_once("\n}") else { return };
    if blade.contains("discard") || blade.contains("frag_depth") { return; }
    let Some(start) = src.find(HEADER) else { return };
    let Some((pcf, _)) = src[start..].split_once("\n}") else { return };
    if !pcf.contains("let n = i32(u.sun_q.x);") { return; }
    let Some(offset) = pcf.find(STEP) else { return };
    src.insert_str(start + offset + STEP.len(), filter);
    if early {
        let at = src.find(ENTRY).unwrap() + "@fragment".len();
        src.insert_str(at, " @early_depth_test(force)");
    }
    eprintln!("veg: plant_light={mode}, early opaque depth={early}");
}

// For fractional texel position f the four linear compares at half offsets
// have weights [1-f, 1, 1, 1, f] over five texels. Merge each edge pair
// with the linear comparison sampler. Finite filter precision can round
// differently. The samples stay inside the existing min/max tile footprint.
const WEIGHTED: &str = r#"
    if (u.sun_q.x == 4.0) {
        let texel = uv * u.sun_bias.w;
        let f = fract(texel);
        let center = floor(texel) + vec2f(0.5);
        let lo = vec2f(2.0) - f;
        let hi = vec2f(1.0) + f;
        let a = (center - vec2f(2.0) + vec2f(1.0) / lo) * ts;
        let b = center * ts;
        let c = (center + vec2f(1.0) + f / hi) * ts;
        let top = lo.x * textureSampleCompareLevel(sun_map, sun_cmp, a, layer, z)
            + textureSampleCompareLevel(sun_map, sun_cmp, vec2f(b.x,a.y), layer, z)
            + hi.x * textureSampleCompareLevel(sun_map, sun_cmp, vec2f(c.x,a.y), layer, z);
        let mid = lo.x * textureSampleCompareLevel(sun_map, sun_cmp, vec2f(a.x,b.y), layer, z)
            + textureSampleCompareLevel(sun_map, sun_cmp, b, layer, z)
            + hi.x * textureSampleCompareLevel(sun_map, sun_cmp, vec2f(c.x,b.y), layer, z);
        let bottom = lo.x * textureSampleCompareLevel(sun_map, sun_cmp, vec2f(a.x,c.y), layer, z)
            + textureSampleCompareLevel(sun_map, sun_cmp, vec2f(b.x,c.y), layer, z)
            + hi.x * textureSampleCompareLevel(sun_map, sun_cmp, c, layer, z);
        return clamp(1.0 - (top * lo.y + mid + bottom * hi.y) * 0.0625, 0.0, 1.0);
    }
"#;

// Fixed centres of the four original quadrants. No screen-space jitter or
// previous-frame visibility. Edges can be sharper on very thin occluders.
const FOUR: &str = r#"
    if (u.sun_q.x == 4.0) {
        let p = vec2f(ts,ts);
        let q = vec2f(ts,-ts);
        let sum = textureSampleCompareLevel(sun_map, sun_cmp, uv - p, layer, z)
            + textureSampleCompareLevel(sun_map, sun_cmp, uv + p, layer, z)
            + textureSampleCompareLevel(sun_map, sun_cmp, uv - q, layer, z)
            + textureSampleCompareLevel(sun_map, sun_cmp, uv + q, layer, z);
        return 1.0 - sum * 0.25;
    }
"#;
