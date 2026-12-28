//! Fill the holes in one reflection wave with live work from the other.
//! Primary scenery, traffic and the gain cutoff run at the original pixel.
//! Only private receiver inputs cross the barrier, never a live ray query.
use super::geology::tuned;

pub(super) fn adapt(d: &wgpu::Device, text: &mut String) {
    if tuned("reflection_wave", 0.) <= 0.5
        || !d.features().contains(wgpu::Features::SUBGROUP)
        || text.contains("fn e28row(")
        || std::env::var_os("RAC_E28_TAP").is_some()
        || std::env::var_os("RAC_WGSL_DIR").is_some()
    {
        return;
    }
    let info = d.adapter_info();
    if info.backend != wgpu::Backend::Vulkan || info.subgroup_min_size != 32
        || info.subgroup_max_size != 32 { return; }
    if let Some((range, replacement)) = prepare(text) {
        text.replace_range(range, &replacement);
    }
}

const HEAD: &str = "@compute @workgroup_size(8,8) fn gloss(@builtin(global_invocation_id) id:vec3u){";
const READ: &str = "let p=vec2i(id.xy);let k=textureLoad(lit,p,0).w;";
const FRONT: &str = "if(front.w<0.){textureStore(reflected,p,front);return;}";
const CUTOFF: &str = "if(k<=budget(0.,.031,.087)){textureStore(reflected,p,vec4f(0.));return;}";
const TAIL: &str = "let z=dist(p);let d=dir(p);let g=textureLoad(gb,p,0);let finish=textureLoad(finishIn,p,0);";

// Rewrite just the common preamble of the two known gloss recipes. The
// entire secondary query, seed, hit shaders and final store stay in situ.
fn prepare(text: &str) -> Option<(std::ops::Range<usize>, String)> {
    if text.matches(HEAD).count()!=1 { return None; }
    let start = text.find(HEAD)?;
    let inside = start + HEAD.len();
    let body = &text[inside..inside + text[inside..].find("\n}")?];
    let split = body.find(TAIL)?;
    let front = body[..split].trim().strip_prefix(READ)?.trim().strip_suffix(CUTOFF)?.trim();
    let secondary = &body[split..];
    if secondary.contains("id.") || body.contains("Barrier(") || body.contains("subgroup")
        || !secondary.contains("RayDesc(1u,3u,.004,75.,origin,r)")
        || !secondary.trim_end().ends_with("textureStore(reflected,p,vec4f(rad*k,k));")
    {
        return None;
    }
    let scenery = !front.is_empty();
    if scenery && (!front.starts_with("var front=l03_primary(p,k);")
        || !front.ends_with(FRONT) || front.matches("return").count()!=1
        || !text.contains("var<private> l03_st_pixel:vec2f;")
        || text.contains("l03_coat_centre="))
    {
        return None;
    }

    let mut entry = String::from("fn mirrorNeedsRay(p:vec2i,k:f32)->bool{\n ");
    entry += &front.replace("return;", "return false;");
    entry += "\n ";
    entry += &CUTOFF.replace("return;", "return false;");
    entry += "\n return true;\n}\n";
    entry += &TRANSFER
        .replace("PIXEL_FIELD", if scenery { "sceneryPixel:vec2f," } else { "" })
        .replace("PIXEL_VALUE", if scenery { ",l03_st_pixel" } else { "" })
        .replace("PIXEL_RESTORE", if scenery { "l03_st_pixel=job.sceneryPixel;" } else { "" });
    Some((start..inside+split, entry))
}

// The two groups are logical halves of the tile. The physical mapping
// can only affect the cost. No subgroup builtins are legal for a 2D
// workgroup on every backend. Use the bijective local invocation index.
// Each second-wave survivor claims one ticket. Each vacant first-wave lane
// gets its exclusive rank among holes, so the first N holes consume those
// tickets once each. Keep both waves in place when more than 32 rays remain
// or either wave was already empty. All returns in mirrorNeedsRay are local
// to that helper. Every invocation reaches the same unconditional barrier.
const TRANSFER: &str = r#"
struct MirrorJob {
 pixel:vec2i,
 gain:f32,
 PIXEL_FIELD
}
var<workgroup> mirrorJobs:array<MirrorJob,32>;
var<workgroup> mirrorFirst:atomic<u32>;
var<workgroup> mirrorCount:atomic<u32>;

@compute @workgroup_size(8,8) fn gloss(@builtin(global_invocation_id) id:vec3u,
 @builtin(local_invocation_index) linearLane:u32){
 let wave=linearLane>>5u;
 let lane=linearLane&31u;
 var p=vec2i(id.xy);
 var k=textureLoad(lit,p,0).w;
 let needed=mirrorNeedsRay(p,k);
 if(needed){
  if(wave==0u){
   atomicOr(&mirrorFirst,1u<<lane);
  }else{
   let ticket=atomicAdd(&mirrorCount,1u);
   mirrorJobs[ticket]=MirrorJob(p,k PIXEL_VALUE);
  }
 }
 workgroupBarrier();
 let used=atomicLoad(&mirrorFirst);
 let pending=atomicLoad(&mirrorCount);
 if(used!=0u && pending!=0u && countOneBits(used)+pending<=32u){
  if(wave!=0u){return;}
  if(!needed){
   let rank=countOneBits((~used)&((1u<<lane)-1u));
   if(rank>=pending){return;}
   let job=mirrorJobs[rank];
   p=job.pixel;
   k=job.gain;
   PIXEL_RESTORE
  }
 }else if(!needed){return;}
 "#;
