//! Intersect the existing pixel masks with the bounds of this wave's actual
//! receivers. There is no depth reprojection, cross-dispatch state or change
//! to the loop that accumulates the surviving lights.
use super::geology::tuned;

pub(super) fn adapt(d: &wgpu::Device, text: &mut String) {
    if tuned("lighting_bins", 0.) <= 0.5
        || !d.features().contains(wgpu::Features::SUBGROUP)
        || text.contains("fn e28row(")
        || std::env::var_os("RAC_WGSL_DIR").is_some()
        || std::env::var_os("RAC_E28_TAP").is_some()
    {
        return;
    }
    let adapter = d.adapter_info();
    if adapter.backend != wgpu::Backend::Vulkan
        || adapter.subgroup_min_size != 32 || adapter.subgroup_max_size != 32
    {
        return;
    }
    let Some(start) = text.find("fn flashes(") else { return };
    if text.matches("fn flashes(").count() != 1 { return; }
    let Some(end) = text[start..].find("\n}").map(|n| n + start) else { return };
    let body = &text[start..end];
    let world = body.starts_with("fn flashes(worldReceiver:");
    // The pixel-first recipes share the same bins and clamped segment
    // distance. They do not have a worldReceiver argument, even on strips.
    if !world {
        let Some((head, _)) = body.split_once('{') else { return };
        if !matches!(head.trim_end(),
            "fn flashes(p:vec2i,z:f32,pos:vec3f,n:vec3f,v:vec3f,pigment:vec3f,m:vec4f,actor:bool)->vec3f" |
            "fn flashes(p:vec2i,z:f32,pos:vec3f,n:vec3f,v:vec3f,pigment:vec3f,m:vec4f,substrate:vec3f,reflector:f32,lit:f32,actor:bool)->vec3f")
            || body.matches("let i=3u*(side*32u+firstTrailingBit(mask));mask&=mask-1u;").count() != 1
            || body.contains("var shadowRay:ray_query;")
        {
            return;
        }
    }
    const LOOP: &str = "for(var side=0u;side<2u;side++){";
    const STEP: &str = "var mask=masks[side];";
    const LIGHT: &str = "let src=cam.flash[i];let dye=cam.flash[i+1u];";
    // Both the plain and the area recipes have the same clamped line test.
    // Accept flash_span's mutable masks too, after it has trimmed the tail.
    for anchor in [
        "masks=select(bins.xy,bins.zw,(idx&1u)!=0u);", LOOP, STEP, LIGHT,
        "let sourceSpan=cam.flash[i+2u];let seg=vec4f(sourceSpan.xyz,abs(sourceSpan.w));",
        "let delta=src.xyz-pos;",
        "let t=clamp(-dot(delta,seg.xyz)/max(.000001,dot(seg.xyz,seg.xyz)),-1.,1.);",
        "let w=delta+t*seg.xyz;let d2=dot(w,w);",
        "let cutoff=1.-d2/(src.w*src.w);",
        "if(cutoff<=0.){continue;}",
    ] {
        if body.matches(anchor).count() != 1 { return; }
    }
    let mut out = body.replace(LOOP, &format!(
        "let receiverBits=nearbyFlashes(masks,pos);\n if((receiverBits.x|receiverBits.y)==0u){{return vec3f(0.);}}\n {LOOP}"
    )).replace(STEP, "var mask=select(receiverBits.x,receiverBits.y,side!=0u);");
    // Area strips already exit without shading on non-world receivers.
    // Plain fill lights use a different convention and must reach the loop.
    if world && body.contains("var strips=vec3f(0.);") && body.contains("if(dye.w<0.){")
        && body.contains("if(!worldReceiver){continue;}")
    {
        out = out.replace(LIGHT, "let dye=cam.flash[i+1u];if(!worldReceiver && dye.w<0.){continue;}let src=cam.flash[i];");
    }
    text.replace_range(start..end, &out);
    text.push_str(FILTER);
}

// Each lane owns one bit of each word, regardless of which cell(s) offered
// it. Check the union but clear only bits already present on a given pixel.
// The gap between axis-aligned boxes lower-bounds the distance for every
// t in [-1,1]. At the coordinate limits below even a 131072-unit intermediate
// has an f32 spacing of 1/64. Expand by 1/8 plus relative slack for the
// squared-distance and cutoff arithmetic. Keep exceptional ranges intact.
const FILTER: &str = r#"
fn flashOutside(offered:u32,lane:u32,baseIndex:u32,lo:vec3f,hi:vec3f)->bool{
 if((offered & (1u<<lane))==0u){return false;}
 let slot=3u*(baseIndex+lane);
 let lamp=cam.flash[slot];
 let span=abs(cam.flash[slot+2u].xyz);
 if(!(all(abs(lamp.xyz)<vec3f(32768.)) && all(span<vec3f(32768.))
     && lamp.w>1.e-8 && lamp.w<8192.)){return false;}
 let gap=max(vec3f(0.),max(lo-lamp.xyz,lamp.xyz-hi)-span);
 let radius=lamp.w*1.0001+.125;
 return dot(gap,gap)>radius*radius;
}
fn nearbyFlashes(bits:vec2u,pos:vec3f)->vec2u{
 // A partial wave can occur at an actor silhouette or on a material branch.
 // Only with a full dense wave does the exclusive rank equal the ballot bit.
 let dense=countOneBits(bits.x)+countOneBits(bits.y)>=4u;
 if(subgroupBallot(dense && all(abs(pos)<vec3f(32768.))).x!=0xffffffffu){return bits;}
 let lane=subgroupExclusiveAdd(1u);
 let offered=subgroupOr(bits);
 let lo=subgroupMin(pos);
 let hi=subgroupMax(pos);
 let dropLow=flashOutside(offered.x,lane,0u,lo,hi);
 let dropHigh=flashOutside(offered.y,lane,32u,lo,hi);
 let rejected=vec2u(subgroupBallot(dropLow).x,subgroupBallot(dropHigh).x);
 return bits & ~rejected;
}
"#;
