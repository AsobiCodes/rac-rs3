//! Optional reduced penumbra sampling. Keep every selected lamp and always
//! retain the last tap of each pattern. Use the same fraction of each strip and keep
//! the original shadow bounds, blocker masks and current posed geometry.
pub(super) fn apply(text: &mut String) {
    let mode = crate::programs::geology::tuned("lamp_samples", 0.) as u32;
    if !matches!(mode, 1 | 2) || super::current() != super::Tier::High
        || std::env::var_os("RAC_WGSL_DIR").is_some()
        || std::env::var_os("RAC_E28_TAP").is_some() { return; }
    let Some(a) = text.find("fn grLamp(") else { return };
    let Some(n) = text[a..].find("\n}") else { return };
    let mut body = text[a..a+n].to_owned();
    // Each interleaved field samples one phase of the disc. Use the same
    // phase, thin evenly, and retain index 23 in the phase that owned it.
    if !body.contains("j==23u") || !body.contains("let v=f32(j);") { return; }
    let samples = if body.matches("budget(6.,6.,3.)").count() == 2
        && body.contains("let j=ki*u32(budget(4.,4.,8.))+phase;") {
        let n = if mode == 1 { 4u32 } else { 3u32 };
        body = body.replace("budget(6.,6.,3.)", &format!("{n}."))
            .replace("ki*u32(budget(4.,4.,8.))+phase",
                &format!("((ki*5u+{}u)/{}u)*4u+phase", (n-1)/2, n-1));
        n
    } else if body.matches("budget(24.,12.,4.)").count() == 2 {
        let n = if mode == 1 { 16u32 } else { 10u32 };
        body = body.replace("budget(24.,12.,4.)", &format!("{n}."))
            .replace("j==23u", &format!("j=={}u", n-1));
        n
    } else { return };
    text.replace_range(a..a+n, &body);
    eprintln!("lamp_samples: {samples} samples for moving penumbrae");
}
