//! Stable ranks on Vulkan devices with fixed 32-wide subgroups. Four full
//! subgroups give a bijection from (subgroup, invocation) to 0..127. Use
//! that logical index for BOTH input lookup and output rank. Physical local
//! indices are used only by the fallback for unusual workgroup partitions.
mod full;

pub(super) fn adapt(d: &wgpu::Device, text: &mut String) {
    if !d.features().contains(wgpu::Features::SUBGROUP) { return; }
    let info = d.adapter_info();
    if info.backend != wgpu::Backend::Vulkan || info.subgroup_min_size != 32
        || info.subgroup_max_size != 32 { return; }
    if let Some(mut code) = rewrite(text) {
        if super::geology::tuned("compact_full", 0.) > 0.5 { full::adapt(&mut code); }
        *text = code;
    }
}

// The shared visibility source also appears in several vertex-only recipes.
// Modify only the compute recipes, and publish all changes together.
fn rewrite(text: &str) -> Option<String> {
    let split = text.contains("fn trim_opaque(");
    if !split && !text.contains("@vertex fn distant(") { return None; }
    let mut code = text.to_owned();
    once(&mut code, OLD_RANKS, RANKS)?;
    header(&mut code, "compact")?;
    once(&mut code, "ranks(lane,keep)", "scanRanks(lane,scanWave,scanSub,scanFast,keep)")?;
    once(&mut code, "ranks(lane,vec2(keep,false))",
        "scanRanks(lane,scanWave,scanSub,scanFast,vec2(keep,false))")?;
    if split {
        header(&mut code, "trim_opaque")?;
        once(&mut code, "var<workgroup> mask_words:array<atomic<u32>,4>;", "")?;
        once(&mut code, "  if(lane<4u){atomicStore(&mask_words[lane],0u);}\n  workgroupBarrier();\n", "")?;
        once(&mut code, "   if(keep){atomicOr(&mask_words[lane/32u],1u<<(lane%32u));}\n", "")?;
        once(&mut code, OLD_TRIM, NEW_TRIM)?;
    }
    Some(code)
}

fn once(code: &mut String, from: &str, to: &str) -> Option<()> {
    let mut matches = code.match_indices(from);
    let at = matches.next()?.0;
    if matches.next().is_some() { return None; }
    code.replace_range(at..at + from.len(), to);
    Some(())
}

fn header(code: &mut String, name: &str) -> Option<()> {
    let entry = format!("@compute @workgroup_size(128) fn {name}(@builtin(workgroup_id) g:vec3u,");
    once(code, &(entry.clone() + "@builtin(local_invocation_index) lane:u32){"), &(entry + INPUTS))
}

const INPUTS: &str = r#"@builtin(local_invocation_index) scanRaw:u32,
 @builtin(subgroup_id) scanWave:u32, @builtin(subgroup_invocation_id) scanSub:u32,
 @builtin(num_subgroups) scanGroups:u32, @builtin(subgroup_size) scanWidth:u32){
 let scanFast=scanGroups==4u && scanWidth==32u;
 let lane=select(scanRaw,scanWave*32u+scanSub,scanFast);"#;

const OLD_RANKS: &str = r#"var<workgroup> bits:array<atomic<u32>,8>;

// Exclusive ranks (xy) and totals (zw) for two independent filters.
fn ranks(lane:u32,keep:vec2<bool>)->vec4u{
 if(lane<8u){atomicStore(&bits[lane],0u);}
 workgroupBarrier();
 let word=lane/32u;
 let bit=1u<<(lane%32u);
 if(keep.x){atomicOr(&bits[word],bit);}
 if(keep.y){atomicOr(&bits[word+4u],bit);}
 workgroupBarrier();
 var rank=vec2u(0);var total=vec2u(0);
 for(var i=0u;i<4u;i++){
  let pair=vec2u(atomicLoad(&bits[i]),atomicLoad(&bits[i+4u]));
  if(i==word){rank=total+countOneBits(pair&vec2u(bit-1u));}
  total+=countOneBits(pair);
 }
 workgroupBarrier();
 return vec4u(rank,total);
}

"#;

// Each filter contributes at most 128, so the two 16-bit sums never carry.
// The first barrier protects reads from the preceding iteration and
// reconverges every invocation before voting. Only lane zero of each full
// subgroup publishes its totals. No subgroup barrier feature is needed.
const RANKS: &str = r#"var<workgroup> scanParts:array<u32,128>;
fn scanRanks(lane:u32,waveIndex:u32,bitIndex:u32,fullWaves:bool,keep:vec2<bool>)->vec4u{
 workgroupBarrier();
 let votes=vec2u(subgroupBallot(keep.x).x,subgroupBallot(keep.y).x);
 if(fullWaves){
  if(bitIndex==0u){scanParts[waveIndex]=countOneBits(votes.x)+(countOneBits(votes.y)<<16u);}
 }else{
  scanParts[lane]=select(0u,1u,keep.x)+select(0u,65536u,keep.y);
 }
 workgroupBarrier();
 var scanBefore=0u;
 var scanCount=0u;
 if(fullWaves){
  let s0=scanParts[0];let s1=scanParts[1];let s2=scanParts[2];let s3=scanParts[3];
  scanBefore=select(0u,s0,waveIndex>0u)+select(0u,s1,waveIndex>1u)+select(0u,s2,waveIndex>2u);
  let lower=countOneBits(votes&vec2u((1u<<bitIndex)-1u));
  scanBefore+=lower.x+(lower.y<<16u);
  scanCount=s0+s1+s2+s3;
 }else{
  for(var j=0u;j<128u;j++){
   let part=scanParts[j];
   scanBefore+=select(0u,part,j<lane);
   scanCount+=part;
  }
 }
 return vec4u(scanBefore&65535u,scanBefore>>16u,scanCount&65535u,scanCount>>16u);
}

"#;

// Preserve the storage barrier between reading and overwriting the same
// list. The next tile cannot overwrite scanParts until scanRanks' barrier.
const OLD_TRIM: &str = r#"  storageBarrier();
  workgroupBarrier();
  var rank=0u;var total=0u;
  for(var k=0u;k<4u;k++){
   let word=atomicLoad(&mask_words[k]);let n=countOneBits(word);
   if(k<lane/32u){rank+=n;}
   if(k==lane/32u){rank+=countOneBits(word&((1u<<(lane%32u))-1u));}
   total+=n;
  }
  if(keep){list[task.x+emitted+rank]=id;}
  emitted+=total;
  workgroupBarrier();"#;

const NEW_TRIM: &str = r#"  storageBarrier();
  let scan=scanRanks(lane,scanWave,scanSub,scanFast,vec2(keep,false));
  if(keep){list[task.x+emitted+scan.x]=id;}
  emitted+=scan.z;"#;
