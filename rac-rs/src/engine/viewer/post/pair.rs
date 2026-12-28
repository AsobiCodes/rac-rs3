//! A half-size GI cell and an AO texel can use one depth read and one
//! bilateral weight. Keep the two original functions for other grids,
//! receivers which skip GI, and the standalone occlusion view.
#[path="light_mask.rs"]
mod light_mask;
pub(super) fn shader(source: String) -> String {
    let source=light_mask::shader(source);
    if crate::devtune::f32("post_pair", 0.) <= 0.5
        || crate::viewer::scene_msaa::msaa() != 1
        || std::env::var_os("RAC_WGSL_DIR").is_some()
    {
        return source;
    }
    let Some(helper) = shared_taps(&source) else { return source };
    let count = 1 + usize::from(source.contains("@fragment fn fs_comp_grade("));
    for anchor in [
        "let near = surface_at(c0);",
        "if (!sky(z) && !gi_skip(c0) && mine > 0.0) {",
        "let gs = gi_at(c0, z) * p.gi.x;",
        "l *= mix(1.0, mix(ao_at(v, near.x), 1.0, fc), near.y);",
    ] {
        if source.matches(anchor).count() != count { return source; }
    }
    // Both reads are from the same filtered center at explicit LOD zero.
    // The alpha test and all four corner taps stay ahead of the RGB use.
    let alpha = "var amin = textureSampleLevel(scene, lsamp, uv, 0.0).a;";
    let rgb = "o.rad = vec4<f32>(to_linear(textureSampleLevel(scene, lsamp, uv, 0.0).rgb), 1.0);";
    if source.matches(alpha).count() != 1 || source.matches(rgb).count() != 1 {
        return source;
    }
    let mut out = source
        .replace(alpha, "let pairCenter = textureSampleLevel(scene, lsamp, uv, 0.0); var amin = pairCenter.a;")
        .replace(rgb, "o.rad = vec4<f32>(to_linear(pairCenter.rgb), 1.0);")
        .replace("let near = surface_at(c0);",
                 "let near = surface_at(c0); var pairAO = 1.0; var pairUsed = false;")
        .replace("let gs = gi_at(c0, z) * p.gi.x;", GATHER)
        .replace("l *= mix(1.0, mix(ao_at(v, near.x), 1.0, fc), near.y);",
                 "if (!pairUsed) { pairAO = ao_at(v, near.x); }\n\t\t\tl *= mix(1.0, mix(pairAO, 1.0, fc), near.y);");
    out.push('\n');
    out.push_str(&helper);
    out.push('\n');
    out
}

// Insert at the original GI call inside all its surface, water and coverage
// tests. Require the exact same fractional texel position, even on odd edges.
const GATHER: &str = r#"var pairGI: vec3<f32>;
            if (p.params.x > 0.0 && near.y > 0.0 && p.gi2.w == 1.0
                && all(textureDimensions(gi_in) == textureDimensions(lin))
                && all(textureDimensions(ao_in) == textureDimensions(lin))
                && all(v.pos.xy * 0.5 - 0.5 == (vec2<f32>(c0) - 0.5) / 2.0)) {
                let pairValue = paired_gi_ao(v, z);
                pairGI = pairValue.rgb;
                pairAO = pairValue.a;
                pairUsed = true;
            } else {
                pairGI = gi_at(c0, z);
            }
            let gs = pairGI * p.gi.x;"#;

// Compare the complete filters after substituting s=1 and equal extents.
// Generate the vector version from the existing AO loop so positions,
// clamping, tap order, accumulation and normalization remain in lockstep.
fn shared_taps(source: &str) -> Option<String> {
    let gi = source.split_once("fn gi_at(c0: vec2<i32>, z: f32) -> vec3<f32> {")?.1.split_once("\n}")?.0;
    let ao = source.split_once("fn ao_at(v: VO, z: f32) -> f32 {")?.1.split_once("\n}")?.0;
    let gi_start = "let h = (vec2<f32>(c0) - 0.5) / f32(2 * s);";
    let ao_start = "let h = v.pos.xy * 0.5 - 0.5;";
    let tap = "textureLoad(ao_in, q, 0).r";
    if !gi.contains("let s = i32(p.gi2.w);")
        || !gi.contains("let gd = vec2<i32>(textureDimensions(gi_in));")
        || !ao.contains("let hs = vec2<i32>(textureDimensions(lin));")
        || !ao.contains(tap) || !ao.contains("var sum = 0.0;")
    {
        return None;
    }
    let same = gi.split_once(gi_start)?.1
        .replace("var sum = vec3<f32>(0.0);", "var sum = 0.0;")
        .replace("gd - vec2<i32>(1)", "hs - vec2<i32>(1)")
        .replace("min(q * s, hs - vec2<i32>(1))", "q")
        .replace("textureLoad(gi_in, q, 0).rgb", tap);
    if same != ao.split_once(ao_start)?.1 { return None; }
    let vector = ao.replace("var sum = 0.0;", "var sum = vec4<f32>(0.0);")
        .replace(tap, "vec4<f32>(textureLoad(gi_in, q, 0).rgb, textureLoad(ao_in, q, 0).r)");
    Some(format!("fn paired_gi_ao(v: VO, z: f32) -> vec4<f32> {{{vector}\n}}"))
}
