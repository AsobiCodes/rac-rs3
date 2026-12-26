enable wgpu_ray_query;
// Input order is primitive order. Blending uses premultiplied RGB and source coverage.
// Zero coverage adds energy without attenuating the destination.
struct Frame{eye:vec4f,r:vec4f,u:vec4f,f:vec4f,now:vec4f,prev:vec4f,params:array<vec4f,12>,tags:array<vec4u,512>,policy:vec4f,actor_light:vec4f,flash:array<vec4f,192>,bins:array<vec4u,1728>}
@group(0) @binding(0) var<uniform> cam:Frame;
@group(0) @binding(1) var depth:texture_depth_2d;
@group(0) @binding(2) var<storage,read> room:array<vec4f>;
@group(0) @binding(3) var world:acceleration_structure;
@group(0) @binding(4) var<storage,read> attr:array<vec4u>;
@group(0) @binding(5) var atlas:texture_2d_array<f32>;
@group(0) @binding(6) var linear:sampler;
@group(0) @binding(7) var images:texture_2d_array<f32>;
// Device-wide brine map, shared with the static and transparent passes.
// Layer 3 carries the two slopes, pigment density and broken lace.
@group(0) @binding(8) var currentChart:texture_2d_array<f32>;
@group(0) @binding(9) var tideRepeat:sampler;
fn tideDetail(p:vec2f,t:f32,foot:f32)->vec4f {
    if(textureNumLayers(currentChart)<4u || foot>=1.2){return vec4f(0.);}
    let uv=p*.102+t*vec2f(-.025,.013);
    let wave=textureSampleLevel(currentChart,tideRepeat,uv,3,clamp(log2(max(1.,52.224*foot)),0.,9.));
    let crossing=vec2f(-p.y,p.x)*.17+t*vec2f(.021,-.014)+(wave.xy-.5)*.021;
    let fold=textureSampleLevel(currentChart,tideRepeat,crossing,3,clamp(log2(max(1.,87.04*foot)),0.,9.));
    let slope=(wave.xy-.5)*.052+(fold.yx-.5)*vec2f(.031,-.031);
    let fade=1.-smoothstep(.31,1.2,foot);
    return vec4f(slope,(wave.b-.42)*.19+(fold.b-.4)*.11,.65*wave.a+.35*fold.a)*fade;
}

struct Vary{ @builtin(position) clip:vec4f,@location(0) w:vec3f,@location(1) uv:vec2f,@location(2) color:vec4f,@location(3) @interpolate(flat) flags:vec2f }
@vertex fn vertex(@location(0) a:vec4f,@location(1) b:vec4f,@location(2) c:vec4f)->Vary{
 let p=a.xyz-cam.eye.xyz;let z=dot(p,cam.f.xyz);
 let xy=vec2f(dot(p,cam.r.xyz)/cam.r.w,dot(p,cam.u.xyz)/cam.u.w)+cam.now.yz*vec2f(2.,-2.)/vec2f(2560.,1440.)*z;
 return Vary(vec4f(xy,cam.params[7].w+cam.params[10].w*z,z),a.xyz,b.xy,c,vec2f(a.w,b.z));
}
@fragment fn fx(v:Vary)->@location(0) vec4f{
 let at=vec2i(v.clip.xy);
 let scene=textureLoad(depth,at,0);
 if(v.clip.z<=scene){discard;}
 let key=room[1028];let kind=i32(v.flags.x);
 let n=normalize(cross(dpdx(v.w),dpdy(v.w))+vec3f(0.,0.,1.e-10));
 let day=room[1030].rgb+room[1029].rgb*(.62*key.w*abs(dot(key.xyz,n)));
 var col=v.color;
 if(v.flags.y>=0.){col*=textureSampleLevel(images,linear,v.uv,i32(v.flags.y),0.);}
 let additive=(kind&1)!=0;
 if((kind&2)!=0){
  let r=v.uv*2.-1.;col.a*=pow(saturate(1.-dot(r,r)),2.);
  let z=cam.params[7].w/max(.000001,scene-cam.params[10].w);
  col.a*=saturate((z-1./v.clip.w)*5.);
 }
 let light=select(.34+day,vec3f(1.),additive);
 return vec4f(col.rgb*light*col.a,select(col.a,0.,additive));
}
// Dynamic flashes (fire, shots) on the water surface: the same binned point
// and line sources the opaque pass uses, with a GGX lobe that follows the
// whole segment, so a flame leaves its stretched reflection in the ripples.
fn poolFlash(p:vec2i,z:f32,pos:vec3f,n:vec3f,v:vec3f,base:vec3f,under:f32)->vec3f{
 let h=min(23u,u32(floor(log2(max(.125,z))*2.+6.)));
 let idx=u32(p.x)/160u+16u*(u32(p.y)/160u+9u*h);
 let bins=cam.bins[min(1727u,idx/2u)];
 let masks=select(bins.xy,bins.zw,(idx&1u)!=0u);
 let refl=reflect(-v,n);let nv=max(.047,dot(n,v));
 var sum=vec3f(0.);
 for(var side=0u;side<2u;side++){
  var mask=masks[side];
  while(mask!=0u){
   let i=3u*(side*32u+firstTrailingBit(mask));mask&=mask-1u;
   let src=cam.flash[i];let dye=cam.flash[i+1u];let seg=cam.flash[i+2u];
   let q=src.xyz-pos;let vv=dot(seg.xyz,seg.xyz);
   let t=clamp(-dot(q,seg.xyz)/max(.000001,vv),-1.,1.);
   let w=q+t*seg.xyz;let d2=dot(w,w);
   let cutoff=1.-d2/(src.w*src.w);
   if(cutoff<=0.){continue;}
   let eff=d2+seg.w*seg.w;
   let power=select(dye.w/eff,-dye.w*inverseSqrt(eff*(eff+vv)),dye.w<0.)*cutoff*cutoff;
   let l=w*inverseSqrt(max(1.e-7,d2));
   let wrap=clamp(seg.w*inverseSqrt(eff),0.,1.);
   let diffuse=base*under*saturate((dot(n,l)+wrap)/(1.+wrap));
   let ar=dot(seg.xyz,refl);
   let along=clamp((ar*dot(q,refl)-dot(q,seg.xyz))/max(.00001,vv-ar*ar),-1.,1.);
   let toward=q+along*seg.xyz;
   let nearest=refl*max(0.,dot(toward,refl))-toward;
   let ls=normalize(toward+nearest*min(1.,seg.w*.74/max(.0001,length(nearest))));
   let hv=normalize(ls+v);let nl=max(.014,dot(n,ls));let nh=saturate(dot(n,hv));
   let a=clamp(.0144+min(.47,seg.w*.43/max(.1,length(toward))),.068,.92);let a2=a*a;
   let den=nh*nh*(a2-1.)+1.;
   let lobe=a2/(3.14159265*den*den)*.5/(nl*sqrt(nv*nv*(1.-a2)+a2)+nv*sqrt(nl*nl*(1.-a2)+a2))*nl;
   let f=.02+.98*pow(1.-saturate(dot(v,hv)),5.);
   sum+=dye.rgb*power*(diffuse+f*lobe/(1.+.054*lobe));
  }
 }
 return sum;
}
@fragment fn pool(v:Vary)->@location(0) vec4f{
 let scene=textureLoad(depth,vec2i(v.clip.xy),0);
 if(v.clip.z<=scene){discard;}
 let dz=cam.params[7].w/max(.000001,scene-cam.params[10].w)-1./v.clip.w;
 let d=normalize(v.w-cam.eye.xyz);let p=v.w.xy;
 let thickness=clamp(dz*abs(d.z),0.,8.);
 let film=tideDetail(p,cam.now.w,cam.r.w/(1280.*v.clip.w*max(.14,abs(d.z))));
 let phase=cam.now.w;
 let slope=vec2f(sin(dot(p,vec2f(4.5,2.1))+phase*1.1),cos(dot(p,vec2f(1.7,-6.8))-phase))*.032+
           vec2f(sin(dot(p,vec2f(-9.1,5.6))+phase*1.7),cos(dot(p,vec2f(11.,6.))+phase*2.1))*.012;
 let crest=sin(p.x*7.3+sin(p.y*2.7+phase)*1.45+phase*1.03)+.55*cos(p.y*15.3+sin(p.x*5.-phase)*1.8);
 let n=normalize(vec3f(slope*1.3-film.xy+.018*vec2f(crest,cos(dot(p,vec2f(6.,-13.))+phase)),1.));let r=reflect(d,n);
 var ray:ray_query;rayQueryInitialize(&ray,world,RayDesc(1u,3u,.025,90.,v.w+n*.035,r));rayQueryProceed(&ray);
 let hit=rayQueryGetCommittedIntersection(&ray);
 let sky=mix(room[1032].rgb,room[1030].rgb,saturate(r.z));
 var rad=sky;
 if(hit.kind!=0u){
  rad=room[1031].rgb;
  if(hit.instance_custom_data==0u && hit.primitive_index<arrayLength(&attr)){
   let a=attr[hit.primitive_index];let row=a.w&4095u;
   if(row<u32(room[1036].x)){
    let rect=room[1040u+5u*row+4u];
    let b=hit.barycentrics;let uv=unpack2x16float(a.x)*(1.-b.x-b.y)+unpack2x16float(a.y)*b.x+unpack2x16float(a.z)*b.y;
    if(rect.z>0.){let tint=textureSampleLevel(atlas,linear,rect.xy+clamp(fract(uv),vec2f(.04),vec2f(.96))*rect.z,i32(rect.w),min(2.,log2(1.+hit.t*.3))).rgb;
     rad=tint*tint*(.27+room[1030].rgb);}
   }
  }
  rad=mix(rad,sky,.18+.52*smoothstep(14.,74.,hit.t));
 }
 let fresnel=.083+.69*pow(1.-saturate(-dot(d,n)),5.);
 // The sun's own mirror image: only where the reflected ray meets open sky, and bounded, so the waves stay readable in it.
 let glare=room[1029].rgb*(pow(saturate(dot(r,room[1028].xyz)),148.)*room[1028].w*select(0.,1.,hit.kind==0u)*min(1.,fresnel+.18));
 let sun=glare/(1.+1.6*max(glare.r,max(glare.g,glare.b)));
 let absorb=1.-exp(-thickness*2.4);let edge=1.-smoothstep(.0,.13,thickness);
 let base=v.color.rgb*v.color.rgb*vec3f(.57,.74,.72);
 let streak=smoothstep(.74,1.28,crest)*smoothstep(.007,.062,slope.x-.48*slope.y);
 let sparkle=room[1029].rgb*(.12*streak+.035*edge+.043*film.a);
 let reflected=rad*(.86+.113*crest)+sparkle;

 let alpha=(fresnel+(1.-fresnel)*absorb)*v.color.a;
 let flash=poolFlash(vec2i(v.clip.xy),1./v.clip.w,v.w,n,-d,base,(1.-fresnel)*absorb);
 let rgb=(fresnel*reflected+(1.-fresnel)*base*absorb*(1.+film.b)+sun+.06*edge*edge+sparkle+flash)*v.color.a;
 return vec4f(rgb,alpha);
}