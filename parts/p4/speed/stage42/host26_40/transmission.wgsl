// Current frame only. An invalid material tag on a sky or actor pixel
// prevents light moving across silhouettes, holes and unrelated surfaces.
struct FieldLight { diffuse:vec4f, gloss:vec4f, plane:vec4f }
@group(0) @binding(33) var<storage,read_write> illumination:array<FieldLight>;
var<private> writing:bool=false;
var<private> localContact:f32=-1.;
var<private> sampleLocation:vec2u;
var<private> openLight:Incident;
const STEP=STEP_WIDTHu;
const SMOOTH=SMOOTH_FIELD;
fn coarse(p:vec2u)->u32 {
 let dims=vec2u(2560u,1440u)/STEP;
 let xy=min(p,dims-vec2u(1));
 return xy.x+xy.y*dims.x;
}
fn fraction(signal:vec3f,available:vec3f)->vec3f{
 return saturate((signal+.0001)/(available+.0001));
}
fn collectLight(p:vec2i,g:vec4u,d:vec3f,z:f32,pos:vec3f,l:Incident){
 let plane=normal(g,d);
 let span=distance(pos,grAnchor());
 if(room[1026].w>=0. && span<3.6 && z<14.){
  localContact=grContact(p,pos,plane,span);
 }
 illumination[coarse(vec2u(p)/STEP)]=FieldLight(
  vec4f(fraction(l.diffuse,openLight.diffuse),f32((g.w&4095u)+1u)),
  vec4f(fraction(l.specular,openLight.specular),z),vec4f(plane,localContact));
}
fn applyLight(p:vec2u,row:u32,z:f32,n:vec3f,l:Incident)->Incident{
 let q=(p+vec2u(select(0u,STEP/2u,SMOOTH)))/STEP;
 let f=vec2f(p)/f32(STEP)-vec2f(q);
 var occ=0.;var valid=0.;
 var df=vec3f(0.);var sf=vec3f(0.);var weight=0.;
 for(var j=0u;j<select(4u,9u,SMOOTH);j++){
  let offset=select(vec2i(i32(j&1u),i32(j>>1u)),vec2i(i32(j%3u)-1,i32(j/3u)-1),SMOOTH);
  let tap=illumination[coarse(vec2u(max(vec2i(0),vec2i(q)+offset)))];
  let ok=tap.diffuse.w==f32(row+1u) && abs(z-tap.gloss.w)<TAP_REACH*max(z,1.)+.002
    && dot(n,tap.plane.xyz)>.96;
  let delta=abs(f-vec2f(offset));
  let kernel=select(.5*(1.5-delta)*(1.5-delta),.75-delta*delta,delta<=vec2f(.5));
  let axis=select(1.-delta,kernel,SMOOTH);
  let value=select(0.,axis.x*axis.y,ok);
  if(tap.plane.w>=0.){
   occ+=tap.plane.w*value;valid+=value;
  }
  weight+=value;
  df+=value*tap.diffuse.xyz;sf+=value*tap.gloss.xyz;
 }
 if(valid>0.){localContact=occ/valid;}
 if(weight==0.){return l;}
 return Incident(l.diffuse*(df/weight),l.specular*(sf/weight));
}
fn collectCell(p:vec2u,metal:bool) {
 writing=true;
 illumination[coarse(p)]=FieldLight(vec4f(0.),vec4f(0.),vec4f(0.,0.,0.,-1.));
 shade(vec3u(p*STEP,0u),false,metal);
}
@compute @workgroup_size(TILE_SIDE,TILE_SIDE) fn vgCollect(@builtin(global_invocation_id) id:vec3u){
 collectCell(id.xy,false);
}
@compute @workgroup_size(TILE_SIDE,TILE_SIDE) fn vgCollectMetal(@builtin(global_invocation_id) id:vec3u){
 collectCell(id.xy,true);
}
