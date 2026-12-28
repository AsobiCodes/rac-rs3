//! Select the ordinary composite only for a certified pair of film programs.
//! Use the actual source on both pipeline creation paths. Never re-open a
//! file at draw time or share the decision across renderers.
use super::{COMP_RETURN, COMP_RETURN_GRADED, Post};

fn digest(text: &str) -> [u8; 32] {
    let mut sha = crate::slim::sha256::Sha256::default();
    sha.update(text.as_bytes());
    sha.end()
}

// post_source appends exactly one newline, then the integrated film. The
// optional AO/GI helper is part of the engine source before that boundary.
fn split<'a>(text: &'a str, end: &str) -> Option<(&'a str, &'a str)> {
    let base = super::pair::shader(super::POST_SHADER.to_owned()).replace("\r\n", "\n");
    let (_, helper) = base.split_once(COMP_RETURN)?;
    text.split_once(&format!("{end}{helper}\n"))
}

pub(super) fn known(text: &str) -> Option<[u8; 32]> {
    if crate::devtune::f32("shore_visible", 0.) <= 0.5
        || std::env::var_os("RAC_WGSL_DIR").is_some()
    {
        return None;
    }
    let spec = crate::looks::get().shore_film.as_ref()?;
    let text = text.replace("\r\n", "\n");
    let (main, film) = split(&text, COMP_RETURN)?;
    (digest(film) == spec.ordinary).then(|| digest(main))
}

// Shores uses fs_comp_grade even at neutral settings. Its only allowed
// differences before the film are the extra uniform, the identity branch
// in grade_curve, and the duplicate entry with that curve at its exit.
pub(super) fn matches(text: &str, ordinary: Option<[u8; 32]>) -> bool {
    let Some(ordinary) = ordinary else { return false };
    if std::env::var_os("RAC_WGSL_DIR").is_some() { return false; }
    let Some(spec) = crate::looks::get().shore_film.as_ref() else { return false };
    let Some((head, film)) = split(text, COMP_RETURN_GRADED) else { return false };
    if digest(film) != spec.shoreline { return false; }
    let Some((base, extra)) = head.split_once(COMP_RETURN) else { return false };
    let base = base.replacen(", pgrade: vec4<f32> };", " };", 1);
    if digest(&base) != ordinary { return false; }
    let Some((_, plain)) = base.split_once("@fragment fn fs_comp(") else { return false };
    let Some((curve, graded)) = extra.split_once("@fragment fn fs_comp_grade(") else { return false };
    plain == graded && curve.contains(
        "fn grade_curve(c: vec3<f32>, k: vec4<f32>) -> vec3<f32> {\n\tif(k.x<=0.){return c;}"
    )
}

impl Post {
    pub(in crate::viewer) fn shore_absent(&self, grade: u32, eye: [f32; 3]) -> bool {
        self.shores.as_ref().is_some_and(|s| s.neutral_matches)
            && crate::looks::get().shore_film.as_ref().is_some_and(|spec| (spec.absent)(grade, eye))
    }
}
