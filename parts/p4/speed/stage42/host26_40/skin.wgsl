// Input bind vertex has position/slot, normal, UV/weight01, weight2/joint012.
// One invocation writes both the indexed raster stream and BLAS positions.
// Longer fur (engine crowd/coat.rs): a third weight from 2 on marks a point whose normal words hold the normal (2 x 12 bits), its way per
// unit of length (3 x 12) and its fall (12). The rows then hold the length (pivot.w) and how the fur trails (root.xyz).
fn part(w:f32,high:bool)->f32{let u=u32(w);return (f32(select(u&4095u,u>>12u,high))-2048.)/2047.;}
struct Pose { x:vec4f,y:vec4f,z:vec4f,pivot:vec4f,root:vec4f }
struct V { p:vec4f,n:vec4f,uv:vec4f,b:vec4f }
struct Output { p:vec4f,uv:vec2f,color:u32,n:u32 }
struct Clock { eye:vec4f,r:vec4f,u:vec4f,f:vec4f,now:vec4f,prev:vec4f,params:array<vec4f,12>,tags:array<vec4u,512> }
@group(0) @binding(0) var<uniform> cam:Clock;
@group(0) @binding(1) var<storage,read> vertices:array<V>;
@group(0) @binding(2) var<storage,read> skeleton:array<Pose>;
@group(0) @binding(3) var<storage,read_write> posed:array<Output>;
@group(0) @binding(4) var<storage,read_write> old:array<vec4f>;
fn rotate(p:vec3f,a:f32)->vec3f{
 let c=cos(a);let s=sin(a);return vec3f(p.x*c-p.y*s,p.x*s+p.y*c,p.z);
}
fn animate(p:vec3f,b:Pose,t:f32)->vec3f{
 let h=b.pivot.w;if(cam.params[11].x<.5){return p;}
 if(h<0.){return b.pivot.xyz+rotate(p-b.pivot.xyz,t*.8)+vec3f(0.,0.,.03*sin(t*3.));}
 let x=rotate(p-b.pivot.xyz,h*.032*sin(3.1*t))+b.pivot.xyz;
 return b.root.xyz+rotate(x-b.root.xyz,.037*sin(2.4*t))+vec3f(0.,0.,.015*h*sin(3.1*t));
}
@compute @workgroup_size(64) fn skin(@builtin(global_invocation_id) id:vec3u){
 let i=id.x;if(i>=arrayLength(&vertices)){return;}
 let a=vertices[i];let hair=a.b.x>=1.5;let weights=vec3f(a.uv.zw,select(a.b.x,a.b.x-2.,hair));
 var normal=a.n.xyz;var way=vec3f(0.);var fall=0.;var lean=vec3f(0.);var long=0.;
 if(hair){
  let o=vec2f(part(a.n.x,false),part(a.n.x,true));let z=1.-abs(o.x)-abs(o.y);let t=max(-z,0.);
  normal=normalize(vec3f(o.x-select(-t,t,o.x>=0.),o.y-select(-t,t,o.y>=0.),z));
  way=.1*vec3f(part(a.n.y,false),part(a.n.y,true),part(a.n.z,false));fall=.1*part(a.n.z,true);
 }
 let still=way;way=vec3f(0.);
 let previous=posed[i].p.xyz;var fresh=false;var p=vec3f(0.);var n=p;
 for(var j=0u;j<3u;j++){
  let w=weights[j];if(w<=.000001){continue;}
  let b=skeleton[u32(a.b[1u+j])];fresh=fresh || b.root.w== -8192.;let m=mat3x3f(b.x.xyz,b.y.xyz,b.z.xyz);
  let bind=a.p.xyz*m+vec3f(b.x.w,b.y.w,b.z.w);
  p+=w*animate(bind,b,cam.now.w);
  if(hair){way+=w*(still*m);lean+=w*b.root.xyz;long=b.pivot.w;}
  let angle=select(.037*sin(2.4*cam.now.w)+b.pivot.w*.032*sin(3.1*cam.now.w),cam.now.w*.8,b.pivot.w<0.);
  // A stretched body: normals go by the inverse of the stretch (actors.rs world_rows).
  let bn=select(normal,normal*b.pivot.xyz,b.pivot.x>0. && cam.params[11].x<.5);
  n+=w*rotate(bn*m,select(0.,angle,cam.params[11].x>.5));
 }
 if(hair && cam.params[11].x<.5){
  // Nothing falls or trails into the skin.
  let up=normalize(n);let down=vec3f(0.,0.,-1.)-up*min(-up.z,0.);let back=lean-up*min(dot(lean,up),0.);
  let size=length(way)/max(length(still),.0001);
  p+=long*(way+down*fall*size+back*length(way)*.6);
 }
 let slot=u32(a.p.w);
 var tint=0x80808080u;
 if(a.n.w>=1. && a.n.w<=16777216. && (cam.tags[slot>>2u][slot&3u]&4224u)==4224u){
  tint=0x80000000u|u32(a.n.w-1.);
 }
 posed[i]=Output(vec4f(p,a.p.w),a.uv.xy,tint,pack4x8snorm(vec4f(normalize(n),0.)));
 old[i]=vec4f(select(p,previous,cam.prev.w>.5 && !fresh),1.);
}