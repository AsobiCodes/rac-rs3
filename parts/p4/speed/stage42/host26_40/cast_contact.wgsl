// The live palette ends in the reserved, per-frame wardrobe root.
// Studio's shared TLAS has static mask 1 and current posed instances on 2.
fn grAnchor()->vec3f{
 let tail=pages[arrayLength(&pages)-1u];
 return select(vec3f(1e6),tail.gain.xyz,tail.info.w== -8192.);
}
fn grPhase(p:vec2i)->f32{
 return fract(52.982*fract(dot(vec2f(p),vec2f(.06711056,.00583715))));
}
fn grContact(px:vec2i,pos:vec3f,gn:vec3f,dst:f32)->f32{
 let feet=dst<1.38 && gn.z>.51;
 let rad=select(.66,.82,feet);
 let s=select(vec3f(0.,0.,1.),vec3f(1.,0.,0.),abs(gn.z)>.77);
 let b=normalize(cross(gn,s));let t=cross(gn,b);
 let count=select(8u,22u,feet);var sum=0.;
 let phase=6.283185*grPhase(px);
 for(var j=0u;j<count;j++){
  let angle=f32(j)*2.39996+phase;let amount=(f32(j)+.37)/f32(count);
  let d=gn*sqrt(1.-amount)+sqrt(amount)*(cos(angle)*b+sin(angle)*t);
  var rq:ray_query;
  rayQueryInitialize(&rq,world,RayDesc(1u,3u,.002,rad,pos+gn*.008,d));
  rayQueryProceed(&rq);
  var h=rayQueryGetCommittedIntersection(&rq);
  if(h.kind!=0u && h.instance_custom_data==0u){
   let id=textureLoad(gb,px,0).w&4095u;
   // An ambient probe can begin inside a reduced static surface.
   // Continue past its exit, keeping any blocker beyond it. Always
   // count posed geometry and the first surface facing this probe.
   if(!tagged(id,1073741952u)){
    let origin=pos+gn*.008;
    for(var crossing=0;crossing<2;crossing++){
     if(h.kind==0u || h.instance_custom_data!=0u || h.front_face || h.t+.0007>=rad){break;}
     rayQueryInitialize(&rq,world,RayDesc(1u,3u,h.t+.0007,rad,origin,d));
     rayQueryProceed(&rq);
     h=rayQueryGetCommittedIntersection(&rq);
    }
   }
  }
  if(h.kind!=0u){sum+=1.-smoothstep(0.,rad,h.t);}
 }
 let settle=select(1.,1.+.64*(1.-smoothstep(.36,1.33,dst)),feet);
 return max(.06,1.-sum/f32(count)*.97*settle);
}
// At a fraction t of the light segment, every sample is between
// t*(ray-width) and t*(ray+width). Intersect that growing volume
// with all caster bounds. A full-size box at the origin overestimated
// the penumbra for long strip lights. Uncertain intervals keep all rays.
struct GrBox { lo:vec3f, hi:vec3f, valid:u32 }
fn grMayHit(p:vec3f,ray:vec3f,strip:vec4f)->GrBox{
 var out=GrBox(vec3f(1e30),vec3f(-1e30),0u);
 let end=arrayLength(&pages)-1u;
 let root=pages[end];
 if(root.info.w!= -8192. || root.gain.w<=0.){out.valid=2u;return out;}
 let count=min(8u,u32(root.gain.w));
 let width=abs(strip.xyz)*.517+vec3f(.78*abs(strip.w)+.01);
 let a=ray-width;
 let b=ray+width;
 let ra=1./select(a,vec3f(1.),abs(a)<vec3f(.0001));
 let rb=1./select(b,vec3f(1.),abs(b)<vec3f(.0001));
 for(var i=1u;i<=count;i++){
  let box=pages[end-i];
  let lo=box.info.xyz-p-vec3f(.001);
  let hi=box.gain.xyz-p+vec3f(.001);
  if(any((lo>max(b,vec3f(0.))) | (hi<min(a,vec3f(0.))))){continue;}
  let x=hi*ra;
  let y=lo*rb;
  let start=max(select(vec3f(0.),x,a<vec3f(-.0001)),select(vec3f(0.),y,b>vec3f(.0001)));
  let stop=min(select(vec3f(1.),x,a>vec3f(.0001)),select(vec3f(1.),y,b<vec3f(-.0001)));
  if(max(max(start.x,start.y),start.z)<=min(min(stop.x,stop.y),stop.z)+.0001){
    out.lo=min(out.lo,lo);
    out.hi=max(out.hi,hi);
    out.valid=1u;
  }
 }
 return out;
}
// Exact line segment rejection inside the already conservative bundle.
// The original query endpoints and the sample set are unchanged.
fn grOne(box:GrBox,ray:vec3f)->bool{
 if(box.valid==2u){return true;}
 if(any((box.lo>max(ray,vec3f(0.))) | (box.hi<min(ray,vec3f(0.))))){return false;}
 let parallel=abs(ray)<vec3f(.0001);
 let inv=vec3f(1.)/select(ray,vec3f(1.),parallel);
 let x=box.lo*inv;let y=box.hi*inv;
 let a=select(min(x,y),vec3f(0.),parallel);
 let z=select(max(x,y),vec3f(1.),parallel);
 return max(max(a.x,a.y),a.z)<=min(min(z.x,z.y),z.z)+.0001;
}
fn grLamp(p:vec3f,ray:vec3f,strip:vec4f,seed:f32)->f32{
 let anchor=grAnchor()+vec3f(0.,0.,.68);
 if(p.z>=anchor.z+.69){return 1.;}
 let l=normalize(ray);
 let span=clamp(dot(anchor-p,l)/max(length(ray),.01),0.,1.);
 if(distance(p+span*ray,anchor)>=1.38+span*strip.w){return 1.;}
 let cover=grMayHit(p,ray,strip);if(cover.valid==0u){return 1.;}
 let x=select(vec3f(0.,0.,1.),vec3f(1.,0.,0.),abs(l.z)>.75);
 let ax=normalize(cross(l,x))*strip.w*.78;let ay=cross(ax,l);
 let tube=strip.xyz*.517;let bias=max(.031,strip.w*.43);
 var sum=0.;
 for(var j=0u;j<24u;j++){
  let v=f32(j);let a=seed*6.2831853+v*2.399963;
  let r=sqrt(fract(.37+.75487767*v+.085*seed));
  let extent=(cos(a)*r)*ax+sin(a)*r*ay+tube*(fract(.314+.5698403*v+.041*seed)*2.-1.);
  let delta=ray+select(extent,vec3f(0.),j==23u);
  if(!grOne(cover,delta)){sum+=1.;continue;}
  var rq:ray_query;
  rayQueryInitialize(&rq,world,RayDesc(5u,2u,.001,max(.002,length(delta)-bias),p,normalize(delta)));
  rayQueryProceed(&rq);
  sum+=select(0.,1.,rayQueryGetCommittedIntersection(&rq).kind==0u);
 }
 return sum/24.;
}
