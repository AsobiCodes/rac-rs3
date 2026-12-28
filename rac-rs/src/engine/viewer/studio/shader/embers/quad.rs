//! Keep the original fragment and depth tests. Only the volume integration
//! inside a large explosion is shared. Each lane samples a different depth
//! along a centre ray, then all four composite the samples in ray order.

const ID: &str = "var<private> pmq_id: u32 = 0xffffffffu;";

pub(in crate::viewer::studio::shader) fn entries(s: &mut String) {
    if !s.contains(ID) { return; }
    for entry in ["fs_part_soft", "fs_part_soft_add", "fs_part_over", "fs_part_over_add"] {
        let header = format!("@fragment fn {entry}(i: VOut) -> SoftOut {{");
        let replacement = format!("@fragment fn {entry}(i: VOut, @builtin(subgroup_invocation_id) pmq_in: u32) -> SoftOut {{ pmq_id = pmq_in;");
        *s = s.replacen(&header, &replacement, 1);
    }
}

// The parent has pinned the complete source of both integration loops.
// Reuse each loop's sample calculation verbatim, including the atlas and
// furnace. If the optional profile changes, keep the full-rate material.
pub(super) fn rays(src: &str) -> Option<String> {
    if src.matches("pm_firewalk(").count() != 2 { return None; }
    let mut s = src.to_owned();
    for (from, to) in [
        ("fn pm_firewalk(start:vec3f,axis:vec3f,s:f32,age:f32,level:f32,steps:u32)->vec3f {",
         "fn pm_firewalk(start:vec3f,axis:vec3f,s:f32,age:f32,level:f32,steps:u32,large:bool)->vec3f {"),
        ("let tau=smoke*stepLen*6.67;", "let tau=smoke*spacing*6.67;"),
        ("let tau=1.-exp2(-gap*4.74*density);", "let tau=1.-exp2(-spacing*4.74*density);"),
        ("pm_firewalk(start,axis,s,age,clamp(lod-3.37,.0,2.),steps);",
         "pm_firewalk(start,axis,s,age,clamp(lod-3.37,.0,2.),steps,pixels<.006 && rr<.76 && crop>.99);"),
        ("for(var h=0u;h<steps;h++){
        let o=stepLen*(f32(h)+.5)-s;
        let p=start+axis*o;", FIRE),
        ("fire+=trans*a*thermal;
        trans*=1.-a;", FIRE_END),
        ("for(var h=0u;h<samples;h++){
        let o=gap*(f32(h)+.43)-span;
        let p=q+o*delta;", COAL),
        ("fire+=trans*tau*emission;
        trans*=1.-tau;", COAL_END),
    ] {
        if s.matches(from).count() != 1 { return None; }
        s = s.replacen(from, to, 1);
    }
    s.push('\n');
    s.push_str(ID);
    s.push_str(include_str!("quad.wgsl"));
    eprintln!("studio: fx_quad sharing large explosion interiors");
    Some(s)
}

const FIRE: &str = r#"let together=pmq_whole(large,steps);
    var origin=start;
    var travel=axis;
    var halfSpan=s;
    if(together){
        let middle=pmq_mean(vec4f(start,s));
        origin=middle.xyz;
        halfSpan=middle.w;
        travel=pmq_mean(vec4f(axis,0.)).xyz;
    }
    let rayStride=select(1u,4u,together);
    let spacing=select(stepLen,2.*halfSpan/f32(steps),together);
    for(var base=0u;base<steps;base+=rayStride){
        let h=base+select(0u,pmq_id&3u,together);
        let o=spacing*(f32(min(h,steps-1u))+.5)-halfSpan;
        let p=origin+travel*o;"#;

const FIRE_END: &str = r#"if(together){
            let integrated=pmq_over(vec4f(fire,trans),vec4f(thermal,select(0.,a,h<steps)),.018);
            fire=integrated.rgb;
            trans=integrated.w;
        }else{
            fire+=trans*a*thermal;
            trans*=1.-a;
        }"#;

const COAL: &str = r#"let together=pmq_whole(samples==6u && rr<.68 && crop>.99 && lod<2.5,samples);
    var origin=q;
    var travel=delta;
    var halfSpan=span;
    if(together){
        let middle=pmq_mean(vec4f(q,span));
        origin=middle.xyz;
        halfSpan=middle.w;
        travel=pmq_mean(vec4f(delta,0.)).xyz;
    }
    let rayStride=select(1u,4u,together);
    let spacing=select(gap,2.*halfSpan/f32(samples),together);
    for(var base=0u;base<samples;base+=rayStride){
        let h=base+select(0u,pmq_id&3u,together);
        let o=spacing*(f32(min(h,samples-1u))+.43)-halfSpan;
        let p=origin+o*travel;"#;

const COAL_END: &str = r#"if(together){
            let integrated=pmq_over(vec4f(fire,trans),vec4f(emission,select(0.,tau,h<samples)),0.);
            fire=integrated.rgb;
            trans=integrated.w;
        }else{
            fire+=trans*tau*emission;
            trans*=1.-tau;
        }"#;
