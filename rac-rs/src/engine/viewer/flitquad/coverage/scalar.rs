//! Derivative and subgroup work stays in the original control flow. Only
//! independent scalar lighting functions with a known body can be skipped
//! for non-writing helper lanes after the material gradients are available.
fn body(src:&str, name:&str, hash:u64) -> Option<usize> {
    let a=src.find(name)?;
    let b=a+src[a..].find("\n}")?+2;
    let h=src[a..b].bytes().filter(|&v|v!=b'\r').fold(0xcbf29ce484222325u64,
        |v,c|(v^u64::from(c)).wrapping_mul(0x100000001b3));
    if h!=hash {return None;}
    Some(a+src[a..b].find('{')?+1)
}

pub(super) fn adapt(src:&mut String, extended:bool) {
    if std::env::var_os("RAC_WGSL_DIR").is_some() || std::env::var_os("RAC_E28_TAP").is_some()
        || crate::devtune::f32("studio_meter",0.)>0.5 || crate::devtune::f32("studio_fallback",0.)>0.5
        || !src.contains("fn at_resolve(vertex:VOut,c:vec4f,gn:vec3f,placed:bool)")
        || !src.contains("fn coat_record(slot:u32)") || !src.contains("// coat record")
        || !src.contains("let dy=dpdy(m.n);") {return;}
    let mut edits=Vec::new();
    for (name,hash,empty) in [
        ("fn st_incident(",0xb94f9d6b406b62ebu64,"StLight(vec3f(0.),vec3f(0.),1.,0.)"),
        ("fn st_reflection(",0x69a5460e095bcaf2,"vec3f(0.)"),
        ("fn sc_impact(",0xbea8946ca47768a1,"vec3f(0.)"),
    ] {
        let Some(at)=body(src,name,hash) else {return;};
        edits.push((at,empty));
    }
    if extended {
        let Some(at)=body(src,"fn at_keyLight(",0xdbbba51b89134786) else {return;};
        edits.push((at,"StLight(vec3f(0.),vec3f(0.),0.,0.)"));
    }
    edits.sort_unstable();
    for (at,value) in edits.into_iter().rev() {
        src.insert_str(at,&format!("\n    if (!st_has_samples) {{ return {value}; }}"));
    }
    if extended {
        // A discarded invocation can still supply derivatives and quad inputs.
        // Leave those regions untouched. Do not promote an early depth write.
        for marker in ["fn fs_moby_a(", "fn fs_moby_b("] {
            let Some(a)=src.find(marker) else {continue;};
            let Some(b)=src[a..].find("\n}") else {continue;};
            let entry=&src[a..a+b];
            if entry.contains("st_has_samples=st_mask_in!=0u;") && entry.matches("discard;").count()==2
                && entry.contains("let ra = moby_a(i, c);") && entry.contains("moby_rgb(i, c), ra)") {
                let body=entry.replace("discard;", "st_has_samples=false; discard;");
                src.replace_range(a..a+b,&body);
            }
        }
    }
    eprintln!("studio: coverage guards for scalar lighting, extended={extended}");
}
