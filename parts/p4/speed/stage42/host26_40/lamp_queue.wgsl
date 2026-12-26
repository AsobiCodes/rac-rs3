// The first dispatch shades ordinary receivers and appends the exceptional
// ones. The second runs the unchanged disk queries, 24 lanes to a bundle.
// The third consumes their results in the original material and lamp order.
// Only this view's active prefix is valid. Overflow stays on the direct path.
struct Bundle {
 origin:vec3f,phase:f32,
 ray:vec3f,blocked:atomic<u32>,
 strip:vec4f,
 lo:vec3f,valid:u32,
 hi:vec3f,pad:u32,
}
struct Receiver {
 pixel:vec2u, count:u32, pad:u32,
 light:array<Bundle,5>,
}
struct LampQueue {
 used:atomic<u32>,spill:atomic<u32>,padding:vec2u,
 items:array<Receiver>,
}
@group(0) @binding(27) var<storage,read_write> lampQueue:LampQueue;
@group(0) @binding(28) var<storage,read_write> lampSizes:array<u32,6>;
var<private> queuedAt:u32=0xffffffffu;
var<private> queuedPixel:vec2u;
var<private> replaying:bool;
var<private> queuedCount:u32;
var<private> doNotQueue:bool;

// A replay also checks the actual floating point inputs. A change to a later
// shading variant can never silently index another lamp's shadow result.
fn priorShadow(p:vec3f,ray:vec3f,b:vec4f,seed:f32)->f32{
 for(var n=0u;n<queuedCount;n++){
  let slot=&lampQueue.items[queuedAt].light[n];
  if(all((*slot).ray==ray) && all((*slot).origin==p) && all((*slot).strip==b) && (*slot).phase==seed){
   return f32(24u-atomicLoad(&(*slot).blocked))/24.;
  }
 }
 return -1.;
}

fn deferShadow(p:vec3f,ray:vec3f,b:vec4f,seed:f32,box:GrBox)->bool {
 if(doNotQueue || queuedCount>=5u){return false;}
 if(queuedCount==0u){
  let k=atomicAdd(&lampQueue.used,1u);
  if(k>=arrayLength(&lampQueue.items)){
   doNotQueue=true;
   atomicAdd(&lampQueue.spill,1u);
   return false;
  }
  queuedAt=k;
  lampQueue.items[k].pixel=queuedPixel;
 }
 let slot=&lampQueue.items[queuedAt].light[queuedCount];
 (*slot).origin=p;(*slot).phase=seed;(*slot).ray=ray;(*slot).strip=b;
 (*slot).lo=box.lo;(*slot).hi=box.hi;(*slot).valid=box.valid;
 atomicStore(&(*slot).blocked,0u);
 queuedCount++;
 lampQueue.items[queuedAt].count=queuedCount;
 return true;
}

@compute @workgroup_size(1)
fn sizeLamps(){
 let n=min(atomicLoad(&lampQueue.used),arrayLength(&lampQueue.items));
 // At most 196608 receivers, split into four rows to stay within the
 // device limit on workgroups per dimension.
 lampSizes[0]=(n+3u)/4u;lampSizes[1]=4u;lampSizes[2]=1u;
 lampSizes[3]=(n+63u)/64u;lampSizes[4]=1u;lampSizes[5]=1u;
}

@compute @workgroup_size(32)
fn traceLamps(@builtin(workgroup_id) group:vec3u,@builtin(local_invocation_index) j:u32){
 let k=group.x*4u+group.y;
 if(j>=24u || k>=min(atomicLoad(&lampQueue.used),arrayLength(&lampQueue.items))){return;}
 let count=lampQueue.items[k].count;
 for(var n=0u;n<count;n++){
  let slot=&lampQueue.items[k].light[n];
  let p=(*slot).origin;let ray=(*slot).ray;let strip=(*slot).strip;let seed=(*slot).phase;
  let cover=GrBox((*slot).lo,(*slot).hi,(*slot).valid);
  let l=normalize(ray);
  let x=select(vec3f(0.,0.,1.),vec3f(1.,0.,0.),abs(l.z)>.75);
  let ax=normalize(cross(l,x))*strip.w*.78;let ay=cross(ax,l);
  let tube=strip.xyz*.517;let bias=max(.031,strip.w*.43);
  let v=f32(j);let a=seed*6.2831853+v*2.399963;
  let r=sqrt(fract(.37+.75487767*v+.085*seed));
  let extent=(cos(a)*r)*ax+sin(a)*r*ay+tube*(fract(.314+.5698403*v+.041*seed)*2.-1.);
  let delta=ray+select(extent,vec3f(0.),j==23u);
  if(!grOne(cover,delta)){continue;}
  var rq:ray_query;
  rayQueryInitialize(&rq,world,RayDesc(5u,2u,.001,max(.002,length(delta)-bias),p,normalize(delta)));
  rayQueryProceed(&rq);
  if(rayQueryGetCommittedIntersection(&rq).kind!=0u){atomicAdd(&(*slot).blocked,1u);}
 }
}

fn replayLighting(k:u32,metalOn:bool){
 if(k>=min(atomicLoad(&lampQueue.used),arrayLength(&lampQueue.items))){return;}
 queuedAt=k;queuedCount=lampQueue.items[k].count;replaying=true;
 let xy=lampQueue.items[k].pixel;
 shade(vec3u(xy,0u),false,metalOn);
}
@compute @workgroup_size(64)
fn finishLighting(@builtin(global_invocation_id) id:vec3u){replayLighting(id.x,false);}
@compute @workgroup_size(64)
fn finishLightingMetal(@builtin(global_invocation_id) id:vec3u){replayLighting(id.x,true);}
