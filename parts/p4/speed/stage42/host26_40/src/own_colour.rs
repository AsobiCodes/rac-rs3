//! A page with a loose picture (mark one eighth in its row number, bare_page.rs) is drawn in the colour of that picture under the disc's own
//! corner colours, as on the PS2. The rooms' hand-made tints (half greyed paint, turquoise on everything greenish, warm walls) were set for
//! the old pictures: they made the dark green walls of the Phoenix bridge brown above and turquoise below. Brightness, shadow and gloss stay
//! ours; of the colour of our lamps a seventh stays. RAC_TUNE own_colour=0 = the tints as before. Under an open sky (day) the tints are weaker and
//! the sun is ours: half of each. Lamps (kind 7) are left alone.
const PLAIN: (&str, &str) = (" if(!legacy){\n  let wet=room[1033].z;", " let plainColour=color;\n if(!legacy){\n  let wet=room[1033].z;");
const KEEP: (&str, &str) = (
    " // Admission of light should not depend on",
    " if(newPaint && kind!=7u){\n  let dim=select(select(1.,.7*(.76+.24*light.x),day<.01),1.,legacy);\n  \
     let gloss=select(.59*highlights*room[1030].w,.617*lightfield.specular*(.63+.37*light.x),legacy)*dim;\n  \
     let lit=select(fill+irradiance,bounce.rgb+lightfield.diffuse,legacy);\n  \
     let own=ownColour(select(color,plainColour*dim,legacy || day<.01),gloss,pigment,bake,lit);\n  \
     color=mix(color,own,select(.5,1.,legacy || day<.01));\n }\n \
     // Admission of light should not depend on",
);
const TEXT: &str = "
fn ownColour(shown:vec3f,gloss:vec3f,pigment:vec3f,bake:vec3f,lit:vec3f)->vec3f{
 let w=vec3f(.238,.687,.075);
 let paint=pigment*pow(max(bake,vec3f(.02)),vec3f(2.2));
 let lamp=clamp(lit/max(dot(lit,w),.0001),vec3f(.3),vec3f(2.));
 let hue=paint/max(dot(paint,w),.000001)*mix(vec3f(1.),lamp,.15);
 let shine=max(gloss,vec3f(0.));
 return hue/max(dot(hue,w),.0001)*max(0.,dot(shown-shine,w))+mix(vec3f(dot(shine,w)),shine,.25);
}
";
pub(crate) fn surface(s: &mut String) {
    if !s.contains("let newPaint=") || crate::programs::geology::tuned("own_colour", 1.) < 0.5 { return }
    if [PLAIN, KEEP].iter().any(|(old, _)| s.matches(old).count() != 1) { eprintln!("own colour: this program has no place for it"); return }
    for (old, new) in [PLAIN, KEEP] { *s = s.replacen(old, new, 1); }
    s.push_str(TEXT);
}
