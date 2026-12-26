//! Style 52: a weapon's window with a liquid behind it, in all lighting programs. The engine brings the material itself
//! (`programs::liquid`), `liquid.wgsl` here reads the place, the weapon's turn and the page.
pub(super) fn apply(s: &mut String) {
    let material = crate::programs::liquid_source();
    if material.is_empty() {
        return;
    }
    for (key, new) in [
        (",lampStrength,pages[slot].info.w);", ",lampStrength,pages[slot].info.w);\n  if(style==52u && !charted){a=liquidWindow(uv,lod,g.z,n,v,z,slot);}"),
        (",vec3f(1.),style==48u);", ",vec3f(1.),style==48u||style==52u);"),
    ] {
        assert_eq!(s.matches(key).count(), 1, "liquid {key}");
        *s = s.replacen(key, new, 1);
    }
    s.push('\n');
    s.push_str(material);
    s.push_str(include_str!("../liquid.wgsl"));
}
