// An entry belongs to a single invocation of the sparse pass. The second
// dispatch reads only this frame's completed entries. No reuse across views.
struct VgCell {
 origin:vec4f, plane:vec4f, lamps:array<vec4f,5>
}
@group(0) @binding(33) var<storage,read_write> vgCells:array<VgCell>;
var<private> vgGather:bool=false;
var<private> vgIndex:u32=0u;
var<private> vgPixel:vec2u;
var<private> vgCount:u32=0u;
var<private> vgReady:bool=false;
var<private> vgWeight:vec4f;
var<private> vgIds:vec4u;
const VG_SIZE=vec2u(2560,1440)/VG_STEP;
const VG_CENTER=VG_STEP/2u;
fn vgBegin(p:vec2u)->bool{
 vgPixel=p;
 if(vgGather){
  vgIndex=(p.y/VG_STEP)*VG_SIZE.x+p.x/VG_STEP;
  vgCells[vgIndex].origin=vec4f(0.);
  vgCells[vgIndex].plane=vec4f(0.,0.,0.,-1.);
  return false;
 }
 return all(p%VG_STEP==vec2u(VG_CENTER));
}
fn vgPlane()->vec3f{
 let q=vec2i(vgPixel);
 return normal(textureLoad(gb,q,0),dir(q));
}
fn vgWeights(pos:vec3f){
 if(vgReady){return;}
 vgReady=true;
 let cellPos=(vec2f(vgPixel)-f32(VG_CENTER))/f32(VG_STEP);
 let corner=vec2i(floor(cellPos));
 let a=fract(cellPos);
 let axis=vgPlane();
 let reach=min(.060,.003+distance(pos,eye())*f32(VG_STEP)*.00165);
 for(var j=0u;j<4u;j++){
  let offset=vec2u(j&1u,j>>1u);
  let loc=vec2u(clamp(corner+vec2i(offset),vec2i(0),vec2i(VG_SIZE)-1));
  let index=loc.x+loc.y*VG_SIZE.x;
  vgIds[j]=index;
  let d=vgCells[index].origin.xyz-pos;
  let n=vgCells[index].plane.xyz;
  let w=select(1.-a,a,offset==vec2u(1));
  let accepted=dot(d,d)<reach*reach && abs(dot(d,axis))<.004 && dot(n,axis)>.985;
  vgWeight[j]=select(0.,w.x*w.y,accepted);
 }
}
fn vgNear(q:vec2i,pos:vec3f,n:vec3f,dst:f32)->f32{
 if(vgGather){
  let strength=grContact(q,pos,n,dst);
  vgCells[vgIndex].origin=vec4f(pos,f32(vgCount));
  vgCells[vgIndex].plane=vec4f(n,strength);
  return strength;
 }
 // Full contact sampling immediately under moving geometry.
 if(dst<1.38){return grContact(q,pos,n,dst);}
 vgWeights(pos);
 var weight=0.;var total=0.;var lo=1.;var hi=0.;
 for(var j=0u;j<4u;j++){
  if(vgWeight[j]<=0.){continue;}
  let c=vgCells[vgIds[j]].plane.w;
  if(c<0.){continue;}
  weight+=vgWeight[j];total+=vgWeight[j]*c;
  lo=min(lo,c);hi=max(hi,c);
 }
 if(weight>.76 && hi-lo<.15){return total/weight;}
 return grContact(q,pos,n,dst);
}
fn vgLamp(k:u32,pos:vec3f,n:vec3f,ray:vec3f,strip:vec4f,seed:f32)->f32{
 let p=pos+n*.008;
 if(vgGather){
  let intensity=grLamp(p,ray,strip,seed);
  if(vgCount<5u){
   if(vgCount==0u){vgCells[vgIndex].plane=vec4f(vgPlane(),-1.);}
   // The lamp index is a room offset, the visibility is an integer
   // number of unblocked rays out of 24. Keep the actual emitter point.
   let code=f32(k*32u)+round(intensity*24.);
   vgCells[vgIndex].lamps[vgCount]=vec4f(pos+ray,code);
   vgCount+=1u;
   vgCells[vgIndex].origin=vec4f(pos,f32(vgCount));
  }
  return intensity;
 }
 let anchor=grAnchor()+vec3f(0.,0.,.68);
 if(p.z>=anchor.z+.69){return 1.;}
 let span=clamp(dot(anchor-p,normalize(ray))/max(length(ray),.01),0.,1.);
 if(distance(p+span*ray,anchor)>=1.38+span*strip.w){return 1.;}
 vgWeights(pos);
 let end=pos+ray;
 let extent=max(.009,min(.09,strip.w*.1));
 var weight=0.;var total=0.;var lo=24.;var hi=0.;
 for(var j=0u;j<4u;j++){
  if(vgWeight[j]<=0.){continue;}
  let index=vgIds[j];
  let count=min(5u,u32(vgCells[index].origin.w));
  for(var r=0u;r<count;r++){
   let c=vgCells[index].lamps[r];
   if(u32(c.w)>>5u!=k){continue;}
   let delta=end-c.xyz;
   if(dot(delta,delta)<extent*extent){
    let value=f32(u32(c.w)&31u);
    weight+=vgWeight[j];total+=vgWeight[j]*value;
    lo=min(lo,value);hi=max(hi,value);
   }
   break;
  }
 }
 if(weight>.76 && hi-lo<=6.){return total/(24.*weight);}
 return grLamp(p,ray,strip,seed);
}
@compute @workgroup_size(8,8) fn vgCollect(@builtin(global_invocation_id) id:vec3u){
 vgGather=true;
 shade(vec3u(id.xy*VG_STEP+VG_CENTER,0u),false,false);
}
@compute @workgroup_size(8,8) fn vgCollectMetal(@builtin(global_invocation_id) id:vec3u){
 vgGather=true;
 shade(vec3u(id.xy*VG_STEP+VG_CENTER,0u),false,true);
}
