// Irradiance for every source after the leading group, plus moving
// attenuation for the leading group. Full resolution material and depth.

const STEP=4u;
const DIRECT_COUNT=LIMITu;
struct Bundle{front:vec4u,back:vec4u,flags:vec4u}
@group(0) @binding(33) var<storage,read_write> illumination:array<Bundle>;
var<private> writing:bool=false;
var<private> localContact:f32=-1.;
var<private> sampleLocation:vec2u;
var<private> openLight:Incident;
var<private> restLight:Incident;
var<private> keyCell:u32=0u;
var<private> haveField:bool=false;
fn coarse(p:vec2u)->u32{
 let dims=vec2u(2560u,1440u)/STEP;
 let xy=min(p,dims-vec2u(1));
 return xy.x+xy.y*dims.x;
}
fn bundle(value:Incident,last:u32)->vec4u{
 return vec4u(pack2x16float(value.diffuse.xy),pack2x16float(vec2f(value.diffuse.z,value.specular.z)),pack2x16float(value.specular.xy),last);
}
fn recover(bits:vec4u)->Incident{
 let z=unpack2x16float(bits.y);
 return Incident(vec3f(unpack2x16float(bits.x),z.x),vec3f(unpack2x16float(bits.z),z.y));
}
fn collectLight(p:vec2i,g:vec4u,d:vec3f,z:f32,pos:vec3f,l:Incident){
 let plane=normal(g,d);
 let span=distance(pos,grAnchor());
 if(room[1026].w>=0. && span<3.6 && z<14.){
  localContact=grContact(p,pos,plane,span);
 }
 let df=saturate((l.diffuse+.0001)/(openLight.diffuse+.0001));
 let sf=saturate((l.specular+.0001)/(openLight.specular+.0001));
 illumination[coarse(vec2u(p)/STEP)]=Bundle(
  bundle(Incident(df,sf),(g.w&4095u)+1u),
  bundle(restLight,bitcast<u32>(z)),
  vec4u(pack4x8snorm(vec4f(plane,0.)),bitcast<u32>(localContact),keyCell,0u));
}
fn applyLight(p:vec2u,row:u32,z:f32,n:vec3f,pos:vec3f)->Incident{
 let q=p/STEP;
 let f=vec2f(p%STEP)/f32(STEP);
 var occ=0.;var valid=0.;
 var df=vec3f(0.);var sf=vec3f(0.);var weight=0.;
 var farD=vec3f(0.);var farS=vec3f(0.);
 // A neighbour with a different lamp list would double count a light
 // already handled in the per-pixel prefix. Reject it before interpolation.
 let groupKey=lampList(pos).x;
 for(var j=0u;j<4u;j++){
  let offset=vec2u(j&1u,j>>1u);
  let tap=illumination[coarse(q+offset)];
  let ok=tap.front.w==row+1u && abs(z-bitcast<f32>(tap.back.w))<.006*max(z,1.)+.002
    && dot(n,unpack4x8snorm(tap.flags.x).xyz)>.96 && groupKey==tap.flags.z;
  let axis=select(1.-f,f,offset==vec2u(1));
  let value=select(0.,axis.x*axis.y,ok);
  let contact=bitcast<f32>(tap.flags.y);
  if(contact>=0.){occ+=contact*value;valid+=value;}
  weight+=value;
  let headLight=recover(tap.front);let tailLight=recover(tap.back);
  df+=value*headLight.diffuse;sf+=value*headLight.specular;
  farD+=value*tailLight.diffuse;farS+=value*tailLight.specular;
 }
 if(valid>0.){localContact=occ/valid;}
 // With no compatible data this pixel runs the complete local loop.
 if(weight==0.){return Incident(vec3f(1.),vec3f(1.));}
 restLight=Incident(farD/weight,farS/weight);haveField=true;
 return Incident(df/weight,sf/weight);
}
fn collectCell(p:vec2u,metal:bool) {
 writing=true;
 illumination[coarse(p)]=Bundle(vec4u(0),vec4u(0),vec4u(0));
 shade(vec3u(p*STEP,0u),false,metal);
}
