//! Pair static solid/cutout commands by their shared first instance.
//! The first render still consumes exactly prefix[0] solid commands. Trim
//! never touches the cutout list of a solid already drawn in that prefix.
mod plants;
pub(super) use plants::report;

pub(super) fn enabled() -> bool {
    crate::programs::geology::tuned("raster_pair", 0.) > 0.5
        && ["RAC_WGSL_DIR", "RAC_E28_TAP"].iter().all(|k| std::env::var_os(k).is_none())
}

pub(crate) fn prefix_bytes(nl: u32) -> u64 {
    // At most one command per nonempty, disjoint instance slice per stream.
    // On larger lists only the original prefix word is available.
    if enabled() && nl <= 4_000_000 { 4 + 8 * u64::from(nl) } else { 4 }
}

pub(crate) fn adapt(text: &mut String, light_id: Option<u8>) {
    if !enabled() { return; }
    if let Some(mut s) = rewrite(text) {
        if let Some(level) = light_id.filter(|&id| id != 0) { plants::adapt(&mut s, level); }
        *text = s;
    }
}

// Both the original and the subgroup scan leave this job selection,
// storage barrier and final command write intact.
fn rewrite(text: &str) -> Option<String> {
    let source = include_str!("../../raster.wgsl");
    let begin = source.find(" let masked=g.y==1u;")?;
    let end = source.find(" let task=workgroupUniformLoad(&job);")?;
    let setup = source.get(begin..end)?;
    let split = " if(lane==0u){prefix[0]=atomicLoad(&stop);}\n}";
    let write = "  commands[i].instances=emitted;";
    let test = "   keep=!blocked(items[id],b);";
    let filter = " var emitted=0u;";
    if [split, setup, write, test, filter].iter().any(|s| text.matches(*s).count() != 1)
        || !text.contains("fn trim_opaque(") || !text.contains("fn split_opaque(")
        || !text.contains("  storageBarrier();") { return None; }
    Some(text.replace(split, MAP)
        .replace(setup, SETUP)
        .replace(filter, SINGLE)
        .replace(test, "   keep=!pairBlocked(id,b);")
        .replace(write, "  commands[i].instances=emitted;\n  if(mate!=0u){commands[mate-1u].instances=emitted;}"))
}

// split_opaque is one group. Every cutout address is cleared before
// marking solid addresses. Within either stream first is unique. Every
// live cutout writes its own skip word, including cutout-only commands.
// No stale entry is read, and neither list data nor counts are changed.
const MAP: &str = r#" if(lane==0u){prefix[0]=atomicLoad(&stop);}
 let pairCap=(arrayLength(&prefix)-1u)/2u;
 let pairBase=arrayLength(&commands)/2u;
 let pairLeaves=atomicLoad(&counts[1]);
 let pairSolids=atomicLoad(&counts[0]);
 for(var j=lane;j<pairLeaves;j+=128u){
  let at=commands[pairBase+j].first;
  if(at<pairCap){prefix[1u+at]=0u;}
 }
 storageBarrier();
 for(var j=lane;j<pairSolids;j+=128u){
  let at=commands[j].first;
  if(at<pairCap){prefix[1u+at]=1u;}
 }
 storageBarrier();
 for(var j=lane;j<pairLeaves;j+=128u){
  let at=commands[pairBase+j].first;
  if(j<pairCap){
   var paired=false;
   if(at<pairCap){
    paired=prefix[1u+at]==1u;
    if(paired){prefix[1u+at]=pairBase+j+1u;}
   }
   prefix[1u+pairCap+j]=select(0u,1u,paired);
  }
 }
}

// Only rigid transforms of the indexed positions can use these bounds.
// Fading geometry shrinks about the foot. Preserve all uncertain items.
fn pairBlocked(id:u32,b:Bounds)->bool{
 let rowStart=arrayLength(&batch)+id*2u;
 if(rowStart+1u>=arrayLength(&boxes)){return false;}
 let it=items[id];
 let original=boxes[rowStart];
 if(any(bitcast<vec4u>(it.x)!=bitcast<vec4u>(original.mid)) ||
    any(bitcast<vec4u>(it.y)!=bitcast<vec4u>(original.half_size)) ||
    any(bitcast<vec4u>(it.z)!=bitcast<vec4u>(boxes[rowStart+1u].mid))){return false;}
 if(!(it.h.w>=0.) || !all(abs(it.x)<=vec4f(1e5)) ||
    !all(abs(it.y)<=vec4f(1e5)) || !all(abs(it.z)<=vec4f(1e5))){return false;}
 return blocked(it,b);
}
"#;

// In trim, the paired cutout workgroup reads only
// the skip word. The solid owner alone accesses both command records,
// including the original instance counts, and compacts the shared list.
const SETUP: &str = r#" let masked=g.y==1u;
 let n=arrayLength(&batch);
 let i=g.x+select(0u,n,masked);
 var mate=0u;
 if(lane==0u){
  job=vec4u(0u);
  let cap=(arrayLength(&prefix)-1u)/2u;
  if(g.x<atomicLoad(&counts[g.y])){
   var owner=true;
   if(masked && g.x<cap){owner=prefix[1u+cap+g.x]==0u;}
   if(!masked && i<prefix[0]){
    commands[i].instances=0u;
   }else if(owner){
    let cmd=commands[i];
    var link=0u;
    if(!masked && cmd.first<cap){link=prefix[1u+cmd.first];}
    if(cmd.instances>=2u || (cmd.instances==1u && (cmd.count>=3072u || link>n))){
     let sample=items[list[cmd.first]];
     let base=u32(sample.c.w);
     for(var t=0u;t<u32(sample.dist.z);t++){
      let k=base+t;let b=batch[k];
      if(b.w!=cmd.first || b.x!=cmd.start){continue;}
      let pairBounds=boxes[k];
      if(u32(abs(pairBounds.mid.w))!=b.y+b.z || u32(pairBounds.half_size.w)!=b.x){continue;}
      if(link>n && link<=2u*n){
       let leaf=commands[link-1u];
       if(b.y!=cmd.count || b.z==0u || b.z!=leaf.count || leaf.first!=cmd.first ||
          leaf.instances!=cmd.instances || leaf.start!=b.x+b.y){continue;}
       mate=link;
      }else if(!select(b.z==0u && b.y==cmd.count,b.y==0u && b.z==cmd.count,masked)){
       continue;
      }
      job=vec4u(cmd.first,cmd.instances,k,(b.y+b.z)/3u);
      break;
     }
    }
   }
  }
 }
"#;

const SINGLE: &str = r#" if(task.y==1u){
  if(lane==0u && pairBlocked(list[task.x],b)){
   commands[i].instances=0u;
   if(mate!=0u){commands[mate-1u].instances=0u;}
   atomicSub(&counts[7],task.w);
  }
  return;
 }
 var emitted=0u;"#;
