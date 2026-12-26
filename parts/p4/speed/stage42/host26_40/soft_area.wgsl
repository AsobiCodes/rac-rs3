// Only the moving loss term is filtered. Depth, surface identity and
// geometric normals must agree before the receiver is eligible.
struct LitBundle{
  ink:array<vec4u,3686400>,
  sx:array<u32,3686400>,sy:array<u32,3686400>,sz:array<u32,3686400>
}
@group(0) @binding(33) var<storage,read_write> fullLit:LitBundle;
var<private> writing:bool=false;
var<private> loc:vec2i;
var<private> interior:u32=0u;
var<private> loss:Incident;
var<private> partialLight:bool=false;
fn saveFull(i:u32,light:Incident,contact:f32){
 var d=bitcast<vec3u>(light.diffuse);var s=bitcast<vec3u>(light.specular);
 var tapBits=bitcast<u32>(contact);
 if(partialLight){
  tapBits|=0x80000000u;
  for(var j=0u;j<3u;j++){
   d[j]=pack2x16float(vec2f(light.diffuse[j]+loss.diffuse[j],loss.diffuse[j]));
   s[j]=pack2x16float(vec2f(light.specular[j]+loss.specular[j],loss.specular[j]));
  }
 }
 fullLit.ink[i]=vec4u(d,tapBits);
 fullLit.sx[i]=s.x;fullLit.sy[i]=s.y;fullLit.sz[i]=s.z;
}
fn band(x:vec3u,j:u32)->vec3f{
 return vec3f(unpack2x16float(x.x)[j],unpack2x16float(x.y)[j],unpack2x16float(x.z)[j]);
}
fn readSpec(i:u32)->vec3u{
 return vec3u(fullLit.sx[i],fullLit.sy[i],fullLit.sz[i]);
}
fn readFull(i:u32)->Incident{
 let record=fullLit.ink[i];
 let ds=record.xyz;let sp=readSpec(i);
 if((record.w&0x80000000u)==0u){return Incident(bitcast<vec3f>(ds),bitcast<vec3f>(sp));}
 let diff=band(ds,0u);let spec=band(sp,0u);
 let di=band(ds,1u);let si=band(sp,1u);
 var td=2.*di;var ts=2.*si;var weight=2.;
 let z=dist(loc);
 for(var j=0u;j<9u;j++){
  if(j==4u){continue;}
  let q=loc+vec2i(i32(j%3u)-1,i32(j/3u)-1);
  let u=u32(q.y*2560+q.x);
  let v=fullLit.ink[u];
  if((v.w&0x80000000u)==0u || abs(z-dist(q))>.021){continue;}
  let dx=band(v.xyz,0u);
  let sx=readSpec(u);let gx=band(sx,0u);
  let contrast=abs(dx-diff)/(.01+diff)+abs(gx-spec)/(.08+spec);
  let w=1.-smoothstep(.10,.39,max(max(contrast.x,contrast.y),contrast.z));
  td+=w*band(v.xyz,1u);ts+=w*band(sx,1u);weight+=w;
 }
 return Incident(max(vec3f(0.),diff-td/weight),max(vec3f(0.),spec-ts/weight));
}
fn smoothReceiver()->bool {
 if(interior!=0u){return interior==2u;}
 let z=dist(loc);let g=textureLoad(gb,loc,0);
 let n=unpack4x8snorm(g.y).xyz;
 var same=true;
 for(var j=0u;j<4u;j++){
  let px=loc+vec2i(select(-1,1,(j&1u)!=0u),select(-1,1,(j&2u)!=0u));
  let h=textureLoad(gb,px,0);
  same=same && ((h.w^g.w)&4095u)==0u && abs(z-dist(px))<.021 &&
   dot(unpack4x8snorm(h.y).xyz,n)>.982;
 }
 interior=select(1u,2u,same);
 return same;
}
