//! Rooms with the even light grid (the shaders' `legacy` branch: the Starship Phoenix) laid cyan on every paint with more green than red
//! (`luminous`, `mint`, `teal`), meant for their cyan lamps: plants, dark steel, sofas and white cushions came out turquoise. The lamps glow by
//! themselves (emitter, diode), so the three go. The same branch greys all paint by half and gives dark paint the look of bare metal: a clearly
//! green one (leaves, green leather) keeps its own colour. RAC_TUNE green_paint=0 = as before (read when the programs are made).
const EDITS: [(&str, &str); 6] = [
    ("let luminous=smoothstep(.001,.128,pigment.g-pigment.r);", "let luminous=0.;"),
    ("let teal=smoothstep(.014,.093,min(pigment.g,pigment.b)-pigment.r);", "let teal=0.;"),
    ("let mint=smoothstep(.066,.24,pigment.g-pigment.r);", "let mint=0.;"),
    ("let enamel=mix(pigment,vec3f(ink),.50)*",
     "let leafy=select(smoothstep(.12,.45,(pigment.g-max(pigment.r,.8*pigment.b))/max(pigment.g,.0001)),0.,actors);\n  let enamel=mix(pigment,vec3f(ink),.50*(1.-leafy))*"),
    ("let coatColor=enamel*mix(vec3f(.64,.77,.94),vec3f(1.09,1.03,1.),bright);",
     "let coatColor=enamel*mix(mix(vec3f(.64,.77,.94),vec3f(1.09,1.03,1.),bright),vec3f(1.),leafy);"),
    ("let baseMetal=select(mix(.72,.24,bright),.63,tagged(slot,536870912u));",
     "let baseMetal=select(mix(.72,.24,bright),.63,tagged(slot,536870912u))*(1.-leafy);"),
];
pub(crate) fn surface(s: &mut String) {
    if !s.contains("let luminous=") || crate::programs::geology::tuned("green_paint", 1.) < 0.5 { return }
    if let Some((old, _)) = EDITS.iter().find(|(old, _)| s.matches(old).count() != 1) { eprintln!("green paint: this program has no place for {old}"); return }
    for (old, new) in EDITS { *s = s.replacen(old, new, 1); }
}
