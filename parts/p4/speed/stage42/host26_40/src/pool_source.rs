//! Keep the existing visibility, ordered blend, emitter bins and one hardware ray.
pub(super) fn shader()->std::borrow::Cow<'static,str> {
    use std::borrow::Cow;
    let original=include_str!("../ordered.wgsl");
    if std::env::var("RAC_LIQUID_RT").as_deref()==Ok("0"){return Cow::Borrowed(original);}
    let Some(begin)=original.find("let phase=cam.now.w;") else{return Cow::Borrowed(original)};
    let Some(tail)=original[begin..].find("var ray:ray_query;") else{return Cow::Borrowed(original)};
    let mut src=original.to_owned();
    // RAC_POOL_SUN=1: the old sun glint, through trees and without a bound, to compare.
    if std::env::var("RAC_POOL_SUN").as_deref()==Ok("1") {
        src=src.replace("let sun=glare/(1.+1.6*max(glare.r,max(glare.g,glare.b)));",
            "let sun=pow(saturate(dot(r,room[1028].xyz)),148.)*room[1028].w*room[1029].rgb;");
    }
    src.replace_range(begin..begin+tail,r#"
 let skin=baySurface(p,cam.now.w,d,1./v.clip.w,thickness);
 let side=select(1.,-1.,d.z>0.);
 var touch=vec3f(0.); // HERO WATER
 let n=normalize(vec3f(-skin.slope-film.xy-touch.xy,1.))*side;
 let crest=skin.crest;
 let bounce=reflect(d,n);
 let r=normalize(vec3f(bounce.xy,side*max(.025,bounce.z*side)));
 "#);
    let Some(first)=src.find("let base=v.color.rgb*v.color.rgb*") else{return Cow::Borrowed(original)};
    let Some(last)=src[first..].find("let sparkle=room[1029].rgb") else{return Cow::Borrowed(original)};
    src.replace_range(first..first+last,r#"
 let base=v.color.rgb*v.color.rgb*vec3f(.57,.74,.72)*skin.transmission;
 let streak=skin.lace;
 "#);
    // The wake and the rings (hero_water.wgsl): the slope before the reflection, the foam as a white cover on the finished colour.
    if super::hero_on() {
        src=src.replace("\r\n","\n");
        for (a,b) in [("var touch=vec3f(0.); // HERO WATER","let touch=heroWater(v.w,cam.r.w/(1280.*v.clip.w*max(.14,abs(d.z))),cam.now.w); // HERO WATER"),
            ("+sparkle+flash)*v.color.a;\n return vec4f(rgb,alpha);","+sparkle+flash)*v.color.a;\n return vec4f(mix(rgb,heroFoam(n)*v.color.a,touch.z),mix(alpha,v.color.a,touch.z));")] {
            assert_eq!(src.matches(a).count(),1,"pool {a}");
            src=src.replacen(a,b,1);
        }
        src.push('\n');
        src.push_str(include_str!("../hero_water.wgsl"));
    }
    src.push('\n');
    src.push_str(include_str!("../liquid_pool.wgsl"));
    Cow::Owned(src)
}
