//! The room table is fixed for the lifetime of a renderer. The mutable air
//! controls touch rows 1032, 1033 and 1035, never the fixture signature.
use super::geology::tuned;

pub fn enabled() -> bool {
    tuned("hall_fold", 0.) > 0.5
        && ["RAC_WGSL_DIR", "RAC_E28_TAP", "RAC_R10_TAP", "RAC_SHADER_ROOMS"]
            .iter().all(|key| std::env::var_os(key).is_none())
}

/// Both warm-up and scene creation pass the original 16 bytes of row 1038.
/// response::light_data can replace x by a negative profile pointer. Only
/// yzw can prove a mismatch across that conversion. Keep old pointers and
/// malformed headers on the full path, even if they look unrelated.
pub fn absent(row: &[u8]) -> bool {
    if row.len() != 16 { return false; }
    let words: [f32; 4] = std::array::from_fn(|i| {
        f32::from_le_bytes(row[4*i..4*i+4].try_into().unwrap())
    });
    words.iter().all(|v| v.is_finite())
        && !words[0].is_sign_negative() && words[1..] != [234., 1., 88.]
}

/// radiometry appends the stock fixture library before the optional L01
/// swap. Only replace that exact suffix. Keep the aerial caller's ordinary
/// fog, its room signal, and the independent scenery library untouched.
pub(super) fn adapt(text: &mut String) {
    const FIXTURES: &str = include_str!("../../fixtures.wgsl");
    if !text.ends_with(FIXTURES) { return; }
    text.truncate(text.len() - FIXTURES.len());
    text.push_str(r#"
fn dv_map()->bool{return false;}
fn dv_hall(p:vec3f)->f32{return 0.;}
fn dv_illumination(p:vec3f,n:vec3f,v:vec3f,col:vec3f,rough:f32,ao:f32,raw:vec3f,actor:bool)->vec3f{return raw;}
fn dv_beamway(v:vec3f,d:f32)->vec3f{return vec3f(0.);}
fn dv_air(view:vec3f,d:f32)->vec3f{return vec3f(0.);}
"#);
}
