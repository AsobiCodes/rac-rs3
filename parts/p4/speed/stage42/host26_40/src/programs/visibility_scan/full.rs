//! Only replace the per-batch candidate walk. The command-building group
//! and the rank/order calculation for partially occupied lists stay intact.
pub(super) fn adapt(code: &mut String) {
    // The cull dispatch increments exactly once after publishing its choice.
    // raster::candidates stores each instance once per eligible tier. Thus a
    // full tally certifies that every ID in this slice passes the filter.
    const OUTPUT: &str = "if(keep){list[b.w+offset+scan.x]=id;}";
    for term in [
        "choice[id.x]=k+1u;\n atomicAdd(&tally[k],1u);",
        "let keep=select(vec2(false),b.yz>vec2u(0),vis!=0u);",
        "keep=choice[id]==k+1u;", "let scan=scanRanks(lane,scanWave,scanSub,scanFast,vec2(keep,false));",
        OLD, OUTPUT,
    ] {
        if code.matches(term).count() != 1 { return; }
    }
    *code = code.replacen(OLD, NEW, 1)
        .replacen(OUTPUT, "if(keep){list[compactSpan.x+offset+scan.x]=id;}", 1);
    code.push_str("\nvar<workgroup> compactRange:vec3u;\n");
}

const OLD: &str = r#" let k=g.y*65534u+g.x-1u;
 if(k>=n){return;}
 let b=batch[k];
 let vis=atomicLoad(&tally[k]);
 if(lane==0u && vis>0u){atomicAdd(&counts[7],(b.y+b.z)/3u*vis);}
 var end=arrayLength(&candidates)-n;
 if(k+1u<n){end=batch[k+1u].w;}
 if(end==b.w+1u){
  if(lane==0u){list[b.w]=candidates[b.w];}
  return;
 }
 var offset=0u;
 for(var start=b.w;start<end;start+=128u){"#;

// Only workgroup_id selects between command generation and this path.
// No lane can exit here before the uniform load. Its tuple controls both
// early returns and every trip through the remaining scan's barriers.
const NEW: &str = r#" let k=g.y*65534u+g.x-1u;
 if(scanRaw==0u){
  compactRange=vec3u(0u);
  if(k<n){
   let vis=atomicLoad(&tally[k]);
   if(vis!=0u){
    let b=batch[k];
    atomicAdd(&counts[7],(b.y+b.z)/3u*vis);
    var stopAt=arrayLength(&candidates)-n;
    if(k+1u<n){stopAt=batch[k+1u].w;}
    compactRange=vec3u(b.w,stopAt,vis);
   }
  }
 }
 let compactSpan=workgroupUniformLoad(&compactRange);
 if(compactSpan.z==0u){return;}
 let end=compactSpan.y;
 if(compactSpan.z==end-compactSpan.x){
  for(var j=compactSpan.x+lane;j<end;j+=128u){
   list[j]=candidates[j];
  }
  return;
 }
 var offset=0u;
 for(var start=compactSpan.x;start<end;start+=128u){"#;
