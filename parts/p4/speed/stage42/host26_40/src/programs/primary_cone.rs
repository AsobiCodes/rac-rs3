//! One atmosphere path for both kinds of primary scenery. Keep all
//! material, mist and illumination inputs in their original pixel lane.
use super::geology::tuned;

pub(super) fn adapt(_d: &wgpu::Device, text: &mut String) {
    if tuned("primary_cone", 0.) <= 0.5
        || text.contains("fn e28row(")
        || !text.contains("fn gloss(")
        || std::env::var_os("RAC_E28_TAP").is_some()
        || std::env::var_os("RAC_WGSL_DIR").is_some()
    {
        return;
    }
    if text.contains("fn l03_primary(px:vec2i,k:f32)") {
        scenery(text);
    }
    probes(text);
}

fn scenery(text: &mut String) {
    const STANDS: &str = "return (l03_at_atmosphere(p,v,d,pixel,lit*room[1030u].w));";
    const CLIFF: &str = "return l03_at_atmosphere(p,v,d,pixel,lit*room[1030u].w);";
    const INDOOR: &str = "if(!l03_rocks_indoors && (b.w&1024u)==0u && l03_indoors(eye()+ray*hit.t)){return vec4f(0.);}";
    const COLOR: &str = "let color=crest_gd_crest(eye()+ray*hit.t,-ray,hit.t,b,hit.barycentrics,l03_st_pixel);";
    const GAIN: &str = "let gain=select(smoothstep(8.,16.,hit.t),smoothstep(.45,1.3,hit.t),(b.w&1024u)!=0u)*(1.-smoothstep(.71*reach,reach,hit.t));";
    const WALL2: &str = "if(l03_walled(p,vec3f(-.99977,.013,.017))){n++;}";
    const WALL3: &str = "if(l03_walled(p,vec3f(.013,.99977,.017))){n++;}";

    // There must be a single consumer of each linear material result.
    // The only consumer of the final colour requires negative front.w.
    for (anchor,count) in [
        ("l03_primary(",2), ("l03_at_atmosphere(",3), ("l03_dv_stands(",2),
        ("crest_gd_crest(",2), ("var front=l03_primary(p,k);",1),
        ("if(front.w<0.){textureStore(reflected,p,front);",1),
        ("if((a.w&1024u)!=0u){return l03_dv_stands(p,v,d,a,weight,pixel);}",1),
        ("l03_st_pixel=vec2f(px)+.5;",1), ("return vec4f(color,-gain);",1),
        (STANDS,1), (CLIFF,1), (INDOOR,1), (COLOR,1), (GAIN,1),
        ("l03_walled(",6), (WALL2,1), (WALL3,1), ("return n>2;",1),
    ] {
        if text.matches(anchor).count()!=count { return; }
    }

    // A gain of zero produces -0, which cannot win the strict front test.
    // It may still receive traffic and reflections through the usual path.
    // The primary query is unchanged, including coplanar ties and poses.
    *text = text.replacen(GAIN,"",1)
        // A zero gain still sets the private pixel seed when the regular
        // indoor test admits this receiver. Secondary hits can consume it.
        .replacen(COLOR,&format!("{GAIN}\n    if(gain==0.){{return vec4f(0.);}}\n    {COLOR}"),1)
        .replacen(STANDS,"return lit*room[1030u].w;",1)
        .replacen(CLIFF,"return lit*room[1030u].w;",1)
        .replacen(COLOR,r#"let point=eye()+ray*hit.t;
    let surface=crest_gd_crest(point,-ray,hit.t,b,hit.barycentrics,l03_st_pixel);
    let color=l03_at_atmosphere(point,-ray,hit.t,l03_st_pixel,surface);"#,1);

    // Roof + at least three side walls. Stop only when every possible
    // outcome of the remaining sides gives exactly the same decision.
    *text = text.replacen(WALL2,&format!("{WALL2}\n    if(n==0){{return false;}}"),1)
        .replacen(WALL3,&format!("{WALL3}\n    if(n!=2){{return n>2;}}"),1);
}

// Air along one view ray probes the brick volume up to 13 times. Use the
// same address calculation for the material irradiance and reflection hit.
// Reuse only integer addresses, never radiance or interpolation weights.
fn probes(text: &mut String) {
    const MAIN: &str = "let brick=vec3f(vec3u(id%shape.x,(id/shape.x)%shape.y,id/(shape.x*shape.y)));";
    const AIR: &str = "let brick=vec3u(id%size.x,(id/size.x)%size.y,id/(size.x*size.y));";
    if text.matches(MAIN).count()!=1 || text.matches(AIR).count()>1 { return; }
    *text = text.replacen(MAIN,"let brick=vec3f(primaryBrick(id,shape.xy));",1)
        .replacen(AIR,"let brick=primaryBrick(id,size.xy);",1);
    text.push_str(BRICK);
}

// Two independent float estimates for the row and slice. Use the estimates
// only after checking BOTH quotient/remainder identities in integer space.
// Each checked product is <= 2^30. Underflow produces a large remainder,
// never a valid coordinate. Large/degenerate layouts use the exact old code.
const BRICK: &str = r#"
fn primaryBrick(id:u32,dims:vec2u)->vec3u{
 if(id<1048576u && all(dims>vec2u(0u)) && all(dims<=vec2u(1024u))){
  let denom=vec2u(dims.x,dims.x*dims.y);
  let rows=vec2u(vec2f(f32(id)+.5)/vec2f(denom));
  let rem=vec2u(id,rows.x)-rows*dims;
  if(all(rows<=vec2u(1048576u)) && all(rem<dims)){
   return vec3u(rem,rows.y);
  }
 }
 return vec3u(id%dims.x,(id/dims.x)%dims.y,id/(dims.x*dims.y));
}
"#;
