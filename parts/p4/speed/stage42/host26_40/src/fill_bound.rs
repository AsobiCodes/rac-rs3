//! The lights made from glowing pieces of the scenery (`append_fill_lights`: negative source extent) overlap along a pipe or a row of
//! lamps, a hand's breadth from the wall and from whoever climbs there. Their sum on one point is bounded: soft from half of the bound
//! on, by the light before it meets the surface, so the surface keeps its picture and a single lamp its full strength. The area recipe
//! has its own budget for them (`strips`) and stays as it is. Live lights (shots, fires) are not touched.
fn once(s: &mut String, before: &str, after: &str) {
    assert_eq!(s.matches(before).count(), 1, "fill bound {before}");
    *s = s.replacen(before, after, 1);
}

/// Bound for the scenery, and for characters (the lamps of the room light them already).
const BOUND: [f32; 2] = [1.6, 0.6];

/// After `fx_visibility::surface`. `RAC_FILL_BOUND` = factor on both bounds, 0 = none (the old look).
pub(super) fn surface(s: &mut String) {
    if !s.contains("fn flashes(") || s.contains("var strips=vec3f(0.);") { return; }
    let k = std::env::var("RAC_FILL_BOUND").ok().and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 0.).unwrap_or(1.);
    if k <= 0. { return; }
    let a = s.find("fn flashes(").unwrap();
    let e = a + s[a..].find("\n}").expect("end of flashes");
    let mut f = s[a..e].to_owned();
    once(&mut f, " var result=vec3f(0.);", " var result=vec3f(0.);var fill=vec3f(0.);var fillLight=vec3f(0.);");
    let at = f.find("result+=incident*").expect("light of a flash");
    let end = at + f[at..].find(';').unwrap() + 1;
    let term = f[at + "result+=".len()..end - 1].to_owned();
    f.replace_range(at..end, &format!(
        "let landed={term};\n  if(sourceSpan.w<0.){{fill+=landed;fillLight+=incident*saturate((dot(n,l)+wrap)/(1.+wrap));}}else{{result+=landed;}}"));
    let [world, cast] = BOUND.map(|b| b * k);
    once(&mut f, " return result;", &format!(
        " let fillPeak=max(fillLight.r,max(fillLight.g,fillLight.b));let fillKnee=.5*select({world:?},{cast:?},actor);\n \
         let fillHeld=min(fillPeak,fillKnee)+fillKnee*(1.-exp(-max(0.,fillPeak-fillKnee)/fillKnee));\n \
         return result+fill*(fillHeld/max(.0001,fillPeak));"));
    s.replace_range(a..e, &f);
}
