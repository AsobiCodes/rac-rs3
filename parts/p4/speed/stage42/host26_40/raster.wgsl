
// Start with the existing command order. Stop the first pass before the first
// heavily instanced command. No sorting through equal depth surfaces.
@group(0) @binding(17) var<storage,read_write> prefix:array<u32>;
struct Bounds { mid:vec4f, half_size:vec4f }
@group(0) @binding(18) var<storage,read> boxes:array<Bounds>;
var<workgroup> stop:atomic<u32>;
@compute @workgroup_size(128) fn split_opaque(@builtin(local_invocation_index) lane:u32){
 let n=min(atomicLoad(&counts[0]),512u);
 if(lane==0u){atomicStore(&stop,n);}
 workgroupBarrier();
 for(var i=lane;i<n;i+=128u){
  if(commands[i].instances>=16u){atomicMin(&stop,i);}
 }
 workgroupBarrier();
 if(lane==0u){prefix[0]=atomicLoad(&stop);}
}

// Current opaque depth only. The box is derived from the indexed positions
// for this exact LOD. Project an enclosing interval, padded for FP roundoff,
// jitter, and subpixel rasterization. Keep near-plane and wide projections.
fn blocked(it:Item,b:Bounds)->bool{
 let p=vec4f(b.mid.xyz,1.);
 let x=vec3f(dot(it.x,p),dot(it.y,p),dot(it.z,p))-eye();
 let a=b.half_size.xyz;
 let mag=abs(b.mid.xyz)+a;
 let guard=vec3f(.002)+.000016*(abs(eye())+vec3f(dot(abs(it.x),vec4f(mag,1.)),dot(abs(it.y),vec4f(mag,1.)),dot(abs(it.z),vec4f(mag,1.))));
 let h=vec3f(dot(abs(it.x.xyz),a),dot(abs(it.y.xyz),a),dot(abs(it.z.xyz),a))+guard;
 let z=dot(cam.f.xyz,x);let d=dot(abs(cam.f.xyz),h);
 let near=z-d;let far=z+d;
 if(!(near>max(1.,cam.params[7].w/(1.-cam.params[10].w))) || any(vec2f(cam.r.w,cam.u.w)<=vec2f(0.))){return false;}
 let xy=vec2f(dot(cam.r.xyz,x),-dot(cam.u.xyz,x));
 let halfxy=vec2f(dot(abs(cam.r.xyz),h),dot(abs(cam.u.xyz),h));
 let scale=wh*.5/vec2f(cam.r.w,cam.u.w);
 let offset=wh*.5+cam.now.yz;
 let low=min((xy-halfxy)/near,(xy-halfxy)/far)*scale+offset-2.;
 let high=max((xy+halfxy)/near,(xy+halfxy)/far)*scale+offset+2.;
 if(any(high<vec2f(0.)) || any(low>=wh)){return true;}
 if(any(high-low>vec2f(320.))){return false;}
 let lo=vec2u(clamp(low,vec2f(0.),wh-1.)/16.);
 let hi=vec2u(clamp(high,vec2f(0.),wh-1.)/16.);
 let limit=cam.params[7].w/near+cam.params[10].w+.000002;
 for(var j=lo.y;j<=hi.y;j++){for(var i=lo.x;i<=hi.x;i++){
  if(!(pyramid[j*160u+i]>limit)){return false;}
 }}
 return true;
}

var<workgroup> job:vec4u;
var<workgroup> mask_words:array<atomic<u32>,4>;
// One workgroup owns a solid-only command and its disjoint list slice.
// Pack in order, never crossing a cutout, LOD or command boundary.
@compute @workgroup_size(128) fn trim_opaque(@builtin(workgroup_id) g:vec3u,@builtin(local_invocation_index) lane:u32){
 let masked=g.y==1u;
 let n=arrayLength(&batch);
 let i=g.x+select(0u,n,masked);
 if(lane==0u){
  job=vec4u(0u);
  if(g.x<atomicLoad(&counts[g.y])){
   let cmd=commands[i];
   if(!masked && i<prefix[0]){
    commands[i].instances=0u;
   }else if(cmd.instances>=2u){
    let sample=items[list[cmd.first]];
    let base=u32(sample.c.w);
    for(var t=0u;t<u32(sample.dist.z);t++){
     let k=base+t;let b=batch[k];
     let sole=select(b.z==0u && b.y==cmd.count,b.y==0u && b.z==cmd.count,masked);
     if(b.w==cmd.first && b.x==cmd.start && sole && boxes[k].mid.w>0.){
      job=vec4u(cmd.first,cmd.instances,k,cmd.count/3u);break;
     }
    }
   }
  }
 }
 let task=workgroupUniformLoad(&job);
 if(task.y==0u){return;}
 let b=boxes[task.z];
 var emitted=0u;
 for(var start=0u;start<task.y;start+=128u){
  if(lane<4u){atomicStore(&mask_words[lane],0u);}
  workgroupBarrier();
  var id=0u;var keep=false;
  if(start+lane<task.y){
   id=list[task.x+start+lane];
   keep=!blocked(items[id],b);
   if(keep){atomicOr(&mask_words[lane/32u],1u<<(lane%32u));}
  }
  storageBarrier();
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
  workgroupBarrier();
 }
 if(lane==0u){
  commands[i].instances=emitted;
  atomicSub(&counts[7],(task.y-emitted)*task.w);
 }
}
