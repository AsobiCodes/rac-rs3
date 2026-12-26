//! Green and cyan paint within two metres of the player shone as a lamp (`actorCoat`, `grSurface`, `grLens`), meant for the lights on his suit.
//! Our suits have charts of their own and never come there; what did were the game's own bodies: a green skin of the Special page, a green
//! enemy or a plant beside him. Off. RAC_TUNE near_green=1 = as before (read when the programs are made).
const EDITS: [(&str, &str); 4] = [
    ("if(distHero<1.86 && rel.z>.35){", "if(distHero<0. && rel.z>.35){"),
    ("if(distHero<1.17 && rel.z>.38){", "if(distHero<0. && rel.z>.38){"),
    ("if(length(rel)<1.86 && rel.z>.35){", "if(length(rel)<0. && rel.z>.35){"),
    ("if(length(rel)>=1.17 || rel.z<=.38){return vec3f(0.);}", "if(length(rel)>=0. || rel.z<=.38){return vec3f(0.);}"),
];
pub(crate) fn surface(s: &mut String) {
    if crate::programs::geology::tuned("near_green", 0.) > 0.5 { return }
    for (old, new) in EDITS { if s.contains(old) { *s = s.replace(old, new); } }
}
