//! Point lights already evaluated in the opaque pass have a screen
//! contribution on water only. Leave the film's light count untouched.
pub(super) fn shader(mut source:String)->String {
    if crate::devtune::f32("post_light",0.)<=0.5 || std::env::var_os("RAC_WGSL_DIR").is_some() {
        return source;
    }
    let Some(start)=source.find("fn fx_light(c0:") else{return source};
    let Some(end)=source[start..].find("\n}") else{return source};
    let mut body=source[start..start+end].to_owned();
    const BEGIN:&str="let hs = vec2<i32>(textureDimensions(lin));";
    const LOOP:&str="for (var k = 0u; k < u32(p.extra.y); k++) {";
    const COLOUR:&str="let c = p.fxl[2u * k + 1u];";
    const SHOT:&str="if (p.q.w <= 0.0 || gi_skip(c0)) { *shot +=";
    if [BEGIN,LOOP,COLOUR,SHOT].iter().any(|a|body.matches(*a).count()!=1) {return source;}
    // The mask is invariant across all the lights of one pixel. In the
    // common case of only weapon lights, skip even the reconstructed normal.
    body=body.replace(COLOUR,"")
        .replace(LOOP,r#"for (var k = firstFx; k < u32(p.extra.y); k++) {
        let c = p.fxl[2u * k + 1u];
        if (!canShoot && c.w > 0.0) {continue;}"#)
        .replace(SHOT,"if (canShoot) { *shot +=")
        .replace(BEGIN,r#"let canShoot = p.q.w <= 0.0 || gi_skip(c0);
    var firstFx = 0u;
    if (!canShoot) {
        while (firstFx < u32(p.extra.y)) {
            if (!(p.fxl[2u*firstFx+1u].w > 0.0)) {break;}
            firstFx++;
        }
        if (firstFx == u32(p.extra.y) && !(p.lash[0].w > 0.0)) {return vec3f(0.0);}
    }
    let hs = vec2<i32>(textureDimensions(lin));"#);
    source.replace_range(start..start+end,&body);
    source
}
