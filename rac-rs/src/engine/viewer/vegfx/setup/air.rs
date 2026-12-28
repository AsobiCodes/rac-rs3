//! Vegetation has its own shader module. Sample the full eye-to-plant
//! interval at four points and omit the extra dust traversal on plant pixels.
//! Keep the original transmittance integration, shafts and surface shadows.
pub(super) fn adapt(src: &mut String) {
    if crate::devtune::f32("plant_air", 0.) < 0.5
        || std::env::var_os("RAC_WGSL_DIR").is_some()
        || !src.contains("st_highlights(at_atmosphere(i.w,")
    {
        return;
    }

    // Restrict edits to the known atmosphere implementation. Its stride and
    // decay are derived from count, so no change to the distance is needed.
    let Some(start) = src.find("fn at_atmosphere(") else { return };
    let Some(len) = src[start..].find("\n}") else { return };
    let body = &src[start..start + len];
    const LIMIT: &str = "let maximum=select(select(7.,13.,budget>1u),24.,budget>2u);";
    const COUNT: &str = "let count=i32(clamp(3.+extent*.63,4.,maximum));";
    const DUST: &str = "at_backlight(v,dist)+at_motes(v,dist)";
    if [LIMIT, COUNT, DUST, "let stride=extent/f32(count);"]
        .iter().any(|key| body.matches(*key).count() != 1)
    {
        return;
    }
    let changed = body.replace(LIMIT, "")
        .replace(COUNT, "let count=4;")
        .replace(DUST, "at_backlight(v,dist)");
    src.replace_range(start..start + len, &changed);
    eprintln!("veg: plant_air active, four atmospheric samples without motes");
}
