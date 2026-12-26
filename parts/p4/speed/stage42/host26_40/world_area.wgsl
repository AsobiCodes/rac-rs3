enable wgpu_ray_query;
struct Frame{eye:vec4f,r:vec4f,u:vec4f,f:vec4f,now:vec4f,prev:vec4f,params:array<vec4f,12>,tags:array<vec4u,512>,policy:vec4f,actor_light:vec4f,flash:array<vec4f,192>,bins:array<vec4u,1728>,metal:array<vec4u,64>,mk:array<vec4f,4>}
fn tagged(slot:u32,bits:u32)->bool{return (cam.tags[slot>>2u][slot&3u]&bits)!=0u;}
@group(0) @binding(0) var<uniform> cam:Frame;
const wh=vec2f(2560.,1440.);
fn eye()->vec3f{return cam.eye.xyz+cam.r.xyz*cam.now.x;}
fn dir(p:vec2i)->vec3f{
 let q=(vec2f(p)+.5-cam.now.yz-wh*.5)*cam.r.w/1280.;
 return cam.f.xyz+cam.r.xyz*q.x-cam.u.xyz*q.y;
}
@group(0) @binding(1) var depth:texture_depth_2d;
@group(0) @binding(2) var gb:texture_2d<u32>;
@group(0) @binding(3) var<storage,read> room:array<vec4f>;
@group(0) @binding(4) var world:acceleration_structure;
@group(0) @binding(5) var visibility:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(6) var sun:texture_2d<f32>;
@group(0) @binding(7) var radiance:texture_storage_2d<rgba16float,write>;
@group(0) @binding(8) var bricks:texture_3d<f32>;
@group(0) @binding(9) var linear:sampler;
struct Page{info:vec4f,gain:vec4f}
@group(0) @binding(10) var<storage,read> pages:array<Page>;
@group(0) @binding(11) var small:texture_2d_array<f32>;
@group(0) @binding(12) var med:texture_2d_array<f32>;
@group(0) @binding(13) var big:texture_2d_array<f32>;
@group(0) @binding(14) var masks:texture_2d_array<u32>;
@group(0) @binding(15) var<storage,read> classes:array<vec4f>;
@group(0) @binding(16) var lit:texture_2d<f32>;
@group(0) @binding(17) var reflected:texture_storage_2d<rgba16float,write>;
@group(0) @binding(18) var<storage,read> attr:array<vec4u>;
@group(0) @binding(19) var air:texture_storage_2d<rgba16float,write>;
fn cell(p:vec3f)->vec4f{
 let a=room[1024];let b=room[1025];let c=floor((p-a.xyz)/a.w);
 if(any(c<vec3f(0.))||any(c>=b.xyz)){return vec4f(0.);}
 return room[u32(b.w+c.x+b.x*(c.y+c.z*b.y))];
}
fn probe(p:vec3f)->vec3f{
 if(room[1026].w<0.){
  let t=(p-room[1037].xyz)/room[1039].xyz;
  if(any(t<vec3f(0.))||any(t>vec3f(1.))){return vec3f(-1.);}
  return vec3f(t.xy,clamp(t.z*.2,.001,.199));
 }
 let c=cell(p);if(c.z<.5){return vec3f(-1.);}
 let a=room[1024];let shape=vec3u(room[1026].xyz);let id=u32(c.z)-1u;
 let brick=vec3f(vec3u(id%shape.x,(id/shape.x)%shape.y,id/(shape.x*shape.y)));
 let local=fract((p-a.xyz)/a.w);
 return (brick+.125+.75*local)/vec3f(shape)*vec3f(1.,1.,.2);
}
fn ambient(p:vec3f,n:vec3f)->vec4f{
 let sky=mix(room[1031].xyz,room[1030].xyz,.5+.5*n.z);
 let legacy=room[1026].w<0.;
 let uv=probe(p+n*select(room[1027].x*.409,.86*room[1039].x/f32(textureDimensions(bricks).x),legacy));
 if(uv.x<0.){return vec4f(.94*sky,.892);}
 let a=textureSampleLevel(bricks,linear,uv,0.);
 let x=textureSampleLevel(bricks,linear,uv+vec3f(0.,0.,.2),0.);
 let y=textureSampleLevel(bricks,linear,uv+vec3f(0.,0.,.4),0.);
 let z=textureSampleLevel(bricks,linear,uv+vec3f(0.,0.,.6),0.);
 let first=(2.*x-1.)*n.x+(2.*y-1.)*n.y+(2.*z-1.)*n.z;
 let ao=clamp(a.w+1.6*first.w,.055,1.);
 if(room[1026].w<0.){return vec4f(sky*(.55+.45*ao)+3.104*a.xyz*a.xyz*max(vec3f(.09),1.+1.68*first.xyz),ao);}
 return vec4f(sky*(.19+.16*ao)+2.252*a.xyz*a.xyz*max(vec3f(.09),1.+1.72*first.xyz),ao);
}
fn ripple(p:vec2f,t:f32)->vec3f{
 var st=p*vec2f(.88,1.31)+.33*vec2f(sin(p.x),cos(p.y));var slope=vec2f(0.);var amp=.024;
 for(var j=0u;j<6u;j++){
  let a=st.x*4.+sin(st.y*1.3+st.x+t*.65)*2.1+t*(1.1+f32(j)*.42);
  slope+=amp*vec2f(cos(a),sin(st.y*4.8+a*.61-t));
  st=mat2x2f(1.44,.916,-.916,1.44)*st+.15*vec2f(cos(st.y),sin(st.x));
  amp*=.78;
 }
 return normalize(vec3f(slope,1.));
}
fn normal(g:vec4u,d:vec3f)->vec3f{
 if(tagged(g.w&4095u,4u)){let p=eye()+d*((cam.params[0].x-eye().z)/d.z);return ripple(p.xy,cam.now.w);}
 let n=normalize(unpack4x8snorm(g.y).xyz+vec3f(0.,0.,.0001));return select(n,-n,dot(n,d)>0.);
}
fn dist(p:vec2i)->f32{let z=textureLoad(depth,p,0);return select(400.,cam.params[7].w/max(.0000001,z-cam.params[10].w),z>0.);}
// Trace the first 18 cm toward the key in the winning depth. This picks up
// Details outside the immutable static structure receive short contacts.
fn shortShadow(pos:vec3f,l:vec3f)->f32{
 let x=pos-eye();let q=vec3f(dot(x,cam.r.xyz),-dot(x,cam.u.xyz),dot(x,cam.f.xyz));
 let step=vec3f(dot(l,cam.r.xyz),-dot(l,cam.u.xyz),dot(l,cam.f.xyz));
 var coverage=0.;
 for(var j=1u;j<=6u;j++){
  let s=q+step*(.03*f32(j));
  let p=vec2i(s.xy*((1280./cam.r.w)/s.z)+wh*.5+cam.now.yz);
  let gap=s.z-dist(p);
  coverage=max(coverage,smoothstep(.013,.032,gap)*(1.-smoothstep(.08,.15,gap)));
 }
 return 1.-.84*coverage;
}
fn contact(p:vec2i,z:f32,n:vec3f,pos:vec3f)->f32{
 var occ=0.;
 for(var i=0u;i<8u;i++){
  let step=array<vec2i,8>(vec2i(4,1),vec2i(-4,-1),vec2i(1,-4),vec2i(-1,4),vec2i(16,12),vec2i(-16,-12),vec2i(12,-16),vec2i(-12,16))[i];
  let s=p+step;let delta=eye()+dir(s)*dist(s)-pos;
  let dd=dot(delta,delta);
  occ+=max(0.,dot(n,delta)*inverseSqrt(dd+.00001)-.08)*max(0.,1.-dd*2.7);
 }
 for(var j=0u;j<8u;j++){
  let a=f32(j)*.785398+.396;
  let q=p+vec2i(vec2f(cos(a),sin(a))*clamp(311./z,5.,51.));
  let delta=eye()+dir(q)*dist(q)-pos;let d2=dot(delta,delta);
  occ+=.86*max(0.,dot(n,delta)*inverseSqrt(d2+.00001)-.045)*saturate(1.-d2*3.);
 }
 return max(.23,exp(-.235*occ));
}
@compute @workgroup_size(8,8) fn sunlight(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy);let z=dist(p);let d=dir(p);let pos=eye()+d*z;
 let g=textureLoad(gb,p,0);let n=normal(g,d);
 let phi=6.283185*fract(dot(vec2f(p),vec2f(.75488,.56984))+cam.now.w*22.);
 var l=normalize(room[1028].xyz+.0051*vec3f(cos(phi),sin(phi),cos(phi)));var direct=0.;var ao=1.;var grounded=0.;
 var reach=710.;let inside=room[1028].w<.001;
 if(inside){
  let group=cell(pos);if(group.y>0.){
   let src=room[u32(room[u32(group.x)].x)];let delta=src.xyz-pos;
   l=normalize(delta+.19*vec3f(cos(phi),sin(phi),0.));reach=max(.005,length(delta)-.075);
  }
 }
 if(z<300.){
  ao=contact(p,z,n,pos);
  if(dot(n,l)>-.1){
   var rq:ray_query;
   let receive=tagged(g.w&4095u,128u)||cam.policy.x>.5;
   let mask=select(select(1u,0u,inside),select(3u,2u,inside),receive);
   rayQueryInitialize(&rq,world,RayDesc(5u,mask,.003,reach,pos+n*.025,l));
   rayQueryProceed(&rq);
   let h=rayQueryGetCommittedIntersection(&rq);
   if(h.kind==0u){
    direct=1.;
    if(z<36.&&!inside){direct=shortShadow(pos+n*.008,l);}
   }else if(!tagged(g.w&4095u,128u) && h.instance_custom_data!=0u && n.z>.48){
    grounded=(1.-smoothstep(.06,1.58,h.t))*smoothstep(.48,.91,n.z);
   }
  }
 }
 textureStore(visibility,p,vec4f(direct,ao,grounded,1.));
}
fn brdf(v:vec3f,l:vec3f,n:vec3f,rough:f32)->f32{
 let h=normalize(v+l);let ndh=saturate(dot(n,h));let ndv=max(.03,dot(n,v));let ndl=max(.02,dot(n,l));
 let a=max(.003,rough*rough);let r=1.-ndh*ndh*(1.-a);
 return min(12.,.5*a/(r*r*(ndv*sqrt(ndl*ndl*(1.-a)+a)+ndl*sqrt(ndv*ndv*(1.-a)+a))));
}
@group(0) @binding(21) var<storage,read> subcells:array<u32>;
fn lampList(pos:vec3f)->vec2u{
 let a=room[1024];let b=room[1025];let x=(pos-a.xyz)/a.w;let c=floor(x);
 if(any(c<vec3f(0.))||any(c>=b.xyz)){return vec2u(0);}
 let index=u32(c.x+b.x*(c.y+c.z*b.y));let start=subcells[index];
 if(start==0u){return vec2u(0);}
 let dim=u32(cam.params[6].x);let sub=vec3u(fract(x)*f32(dim));
 let table=subcells[start+sub.x+dim*(sub.y+dim*sub.z)];
 return vec2u(table>>5u,table&31u);
}
// Dielectric top layer. GTR2 distribution, Smith visibility, Schlick Fresnel.
fn coat(n:vec3f,v:vec3f,l:vec3f,rough:f32,amount:f32)->vec2f{
 let h=normalize(l+v);let nl=saturate(dot(n,l));let nv=max(.0001,dot(n,v));let nh=saturate(dot(n,h));
 let a=clamp(rough*.37+.064,.082,.39);let a2=a*a*a*a;
 let den=max(.00001,1.+nh*nh*(a2-1.));
 let d=a2/(3.14159265*den*den);
 let vis=.5/max(.0001,nl*sqrt(nv*nv*(1.-a2)+a2)+nv*sqrt(nl*nl*(1.-a2)+a2));
 let f=amount*(.04+.96*pow(1.-saturate(dot(v,h)),5.));
 return vec2f((1.-f)*(1.-f),min(12.,d*vis*f));
}
struct Incident{diffuse:vec3f,specular:vec3f}
fn lamps(pos:vec3f,n:vec3f,v:vec3f,base:vec3f,rough:f32,finish:f32,metal:f32)->Incident{
 let q=lampList(pos);var result=Incident(vec3f(0.),vec3f(0.));
 let mirrorDir=reflect(-v,n);let nv=max(.025,dot(n,v));let f0=mix(vec3f(.039),max(base,vec3f(.041)),metal);
 let legacy=room[1026].w<0.;
 var rays=0;
 for(var j=0u;j<q.y;j++){
  let k=subcells[q.x+j];let a=room[k];let e=room[k+1];let b=room[k+2];let face=room[k+3];
  let c=a.xyz-pos;let vv=dot(b.xyz,b.xyz);let t=clamp(-dot(b.xyz,c)/max(.000001,vv),-1.,1.);
  let w=c+b.xyz*t;let r2=dot(w,w);let gate=1.-r2/(a.w*a.w);
  if(gate<=0.||r2<.0001){continue;}
  let inv=inverseSqrt(r2);let l=w*inv;let aim=-dot(l,face.xyz);
  var cone=mix(1.,saturate(.19+.92*aim),face.w);
  if(face.w<0.){cone=smoothstep(inverseSqrt(1.+face.w*face.w),inverseSqrt(1.+.332*face.w*face.w),aim);}
  let power=e.w*gate*gate*cone/(r2+2.*b.w*b.w+.32*vv+.35);
  let wrap=min(.25,.6*b.w*inv);let ndl=dot(n,l);
  if(power<.001||ndl+wrap<=0.){continue;}
  let vr=dot(b.xyz,mirrorDir);let ts=clamp((vr*dot(c,mirrorDir)-dot(c,b.xyz))/max(.001,vv-vr*vr),-1.,1.);
  let specL=normalize(c+ts*b.xyz);let halfDir=normalize(v+specL);let nh=saturate(dot(n,halfDir));let nl=max(0.,ndl);
  let width=min(.85,rough*rough+.56*b.w*inv);let a2=width*width;
  let d=max(.0001,1.-nh*nh*(1.-a2));let ns=max(.02,dot(n,specL));
  let visibility=.5/max(.001,nv*sqrt(ns*ns*(1.-a2)+a2)+ns*sqrt(nv*nv*(1.-a2)+a2));
  let lobe=a2/(d*d)*visibility*nl;
  let fresnel=f0+(1.-f0)*pow(1.-saturate(dot(v,halfDir)),5.);
  let factor=saturate((ndl+wrap)/(1.+wrap));var attenuation=1.;
  let rating=power*(factor+min(2.5,lobe*max(fresnel.x,max(fresnel.y,fresnel.z))));
  if(rays<3 && rating>.025 && room[1028].w<.001){
   rays+=1;let wRay=c+b.xyz*mix(t,ts,clamp(lobe*.1,0.,.79));
   var rq:ray_query;
   rayQueryInitialize(&rq,world,RayDesc(5u,1u,.025,max(.03,length(wRay)-max(.11,b.w)),pos+n*.024,normalize(wRay)));rayQueryProceed(&rq);
   if(rayQueryGetCommittedIntersection(&rq).kind!=0u){attenuation=mix(1.,.055,smoothstep(.025,.065,rating));}
  }
  let light=power*e.rgb*attenuation;
  result.diffuse+=light*factor;
  let coa=max(a2*.53,.003);
  let dc=max(.0001,1.-nh*nh*(1.-coa));
  let vc=.5/max(.001,nv*sqrt(nl*nl*(1.-coa)+coa)+nl*sqrt(nv*nv*(1.-coa)+coa));
  let lacquer=finish*.042*coa*vc*nl/(dc*dc);
  result.specular+=light*(fresnel*(lobe/(1.+.085*lobe))+lacquer/(1.+3.*lacquer));
 }
 return result;
}
// Style 48 uses three reserved descriptors. The emitter has its own UV set,
// footprint, animation and mask. Bank views decode sRGB exactly once.
fn pictureSample(pg:Page,uv:vec2f,lod:f32)->vec4f{
 let layer=i32(pg.info.y);
 switch u32(pg.info.x){
  case 0u:{return textureSampleLevel(small,linear,uv,layer,lod+7.-f32(8u-textureNumLevels(small)));}
  case 1u:{return textureSampleLevel(med,linear,uv,layer,lod+9.-f32(8u-textureNumLevels(med)));}
  default:{return textureSampleLevel(big,linear,uv,layer,lod+10.322-f32(8u-textureNumLevels(big)));}
 }
}
fn pictureGlow(ticket:f32,bits:u32)->vec3f{
 if(!(ticket<=-1. && ticket>=-2046.)){return vec3f(0.);}
 let at=u32(-ticket)-1u;
 if(at+2u>=arrayLength(&pages)){return vec3f(0.);}
 let picture=pages[at];let mask=pages[at+1u];let transform=pages[at+2u];
 let st=vec2f(f32(bits&4095u),f32((bits>>12u)&4095u))/4095.;
 let coord=vec4f(st,1.,cam.now.w);
 let uv=fract(vec2f(dot(transform.info,coord),dot(transform.gain,coord)));
 let footprint=max(length(transform.info.xy),length(transform.gain.xy));
 let lod=f32((bits>>24u)&127u)*.25-24.+log2(max(.00001,footprint));
 let texel=pictureSample(picture,uv,lod);
 var coverage=texel.a;
 if(mask.info.x>=0.){
  coverage=dot(pictureSample(mask,uv,lod),mask.gain);
 }
 return texel.rgb*picture.gain.rgb*saturate(coverage);
}


fn samplePage(slot:u32,uv:vec2f,lod:f32)->vec4f{
 let pg=pages[slot];let layer=i32(pg.info.y);var c=vec3f(0.);
 switch u32(pg.info.x){
 case 0u:{c=textureSampleLevel(small,linear,uv,layer,lod+7.-f32(8u-textureNumLevels(small))).rgb;}
 case 1u:{c=textureSampleLevel(med,linear,uv,layer,lod+9.-f32(8u-textureNumLevels(med))).rgb;}
 default:{c=textureSampleLevel(big,linear,uv,layer,lod+10.322-f32(8u-textureNumLevels(big))).rgb;}
 }
 return vec4f(c*pg.gain.rgb,1.);
}
fn surface(slot:u32,uv:vec2f,g:vec4u)->vec4f{
 let pg=pages[slot];let anis=f32(g.w>>26u)/63.;
 let major=f32((g.w>>12u)&16383u)/256.-24.;
 var axis=vec2f(unpack4x8snorm(g.y).w,unpack4x8unorm(g.z).w*2.-1.);
 if((cam.tags[slot>>2u][slot&3u]&0x3f1080u)==0x301080u){
  axis.y=select(-1.,1.,(g.z&0x80000000u)!=0u)*sqrt(max(0.,1.-axis.x*axis.x));
 }
 let lod=major+log2(max(.25,1.-anis))-.85;
 let d=axis*exp2(major)*.125;
 var c=samplePage(slot,uv,lod).rgb;
 if(anis>.35){
  c=.25*(samplePage(slot,uv-3.*d,lod)+samplePage(slot,uv-d,lod)+samplePage(slot,uv+d,lod)+samplePage(slot,uv+3.*d,lod)).rgb;
 }
 var kind=pg.info.z;
 if(pg.info.w>0.){kind=f32(textureLoad(masks,vec2i(uv*255.99),i32(pg.info.w)-1,0).x);}
 return vec4f(c,kind);
}
@group(0) @binding(20) var atlas:texture_2d_array<f32>;
fn reliefTile(tile:vec4f,uv:vec2f,mip:f32)->vec4f{
 let rim=min(.375,.52*exp2(ceil(mip))/max(1.,tile.z*512.));
 let st=tile.xy+clamp(fract(uv),vec2f(rim),vec2f(1.-rim))*tile.z;
 return textureSampleLevel(atlas,linear,st,i32(tile.w),mip);
}
fn chart(index:u32)->vec4f{
 return vec4f(vec2f(f32(index&1u),f32((index>>1u)&1u))*.5,.5,f32(index>>2u));
}
// Keep the relief normal and the actual per-texel roughness for the reflection ray.
@group(0) @binding(23) var finishOut:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(24) var finishIn:texture_2d<f32>;
fn tileUV(uv:vec2f,mirror:bool)->vec2f{
 return select(fract(uv),vec2f(1.-abs(2.*fract(.5*uv.x)-1.),fract(uv.y)),mirror);
}
fn sheet(layer:i32,q:vec2f,mip:f32)->vec3f{
 let v=min(vec2f(.999999),q)*2.;
 let sub=vec2i(v);
 let at=(fract(v)*506.+3.)/512.;
 let tile=220+4*layer+sub.y*2+sub.x+select(0,4,layer>=5);
 return textureSampleLevel(atlas,linear,at,tile,max(0.,mip+.918)).rgb;
}
@compute @workgroup_size(8,8) fn lighting(@builtin(global_invocation_id) id:vec3u){shade(id,false,false);}
@compute @workgroup_size(8,8) fn actorLight(@builtin(global_invocation_id) id:vec3u){shade(id,true,false);}
@compute @workgroup_size(8,8) fn lightingMetal(@builtin(global_invocation_id) id:vec3u){shade(id,false,true);}
@compute @workgroup_size(8,8) fn actorLightMetal(@builtin(global_invocation_id) id:vec3u){shade(id,true,true);}
fn flashes(worldReceiver:bool,p:vec2i,z:f32,pos:vec3f,n:vec3f,v:vec3f,pigment:vec3f,m:vec4f,substrate:vec3f,reflector:f32,lit:f32,actor:bool)->vec3f {
 let h=min(23u,u32(floor(log2(max(.125,z))*2.+6.)));
 let idx=u32(p.x)/160u+16u*(u32(p.y)/160u+9u*h);
 let bins=cam.bins[idx/2u];
 let masks=select(bins.xy,bins.zw,(idx&1u)!=0u);
 var result=vec3f(0.);
 var strips=vec3f(0.);
 let ray=reflect(-v,n);
 for(var side=0u;side<2u;side++){
  var mask=masks[side];
  while(mask!=0u){
   let i=3u*(side*32u+firstTrailingBit(mask));mask&=mask-1u;
   let src=cam.flash[i];let dye=cam.flash[i+1u];let seg=cam.flash[i+2u];
   let delta=src.xyz-pos;
   let t=clamp(-dot(delta,seg.xyz)/max(.000001,dot(seg.xyz,seg.xyz)),-1.,1.);
   let w=delta+t*seg.xyz;let d2=dot(w,w);
   let cutoff=1.-d2/(src.w*src.w);
   if(cutoff<=0.){continue;}
   let l=w*inverseSqrt(max(1.e-7,d2));
   let nl=saturate(dot(n,l));let wrap=clamp(seg.w*inverseSqrt(d2+seg.w*seg.w),0.,1.);
   if(dye.w<0.){
    // Integrated falloff of a finite line, softened by its cross section.
    // The two endpoint distances give a bounded approximation to the
    // average inverse-square irradiance along the segment.
    let radius2=seg.w*seg.w;
    let vv=dot(seg.xyz,seg.xyz);
    let eff=d2+radius2;
    let power=(-dye.w)*cutoff*cutoff*inverseSqrt(eff*(eff+vv));
    let lambert=saturate((dot(n,l)+wrap)/(1.+wrap));
    let diffuse=pigment*(1.-m.y)*lambert;
    // Closest point to the reflected half-ray. A finite emitter widens the
    // specular footprint across the strip and terminates at the two ends.
    let vr=dot(seg.xyz,ray);
    let tSpec=clamp((vr*dot(delta,ray)-dot(delta,seg.xyz))/max(.00001,vv-vr*vr),-1.,1.);
    let r=delta+tSpec*seg.xyz;
    let along=max(0.,dot(ray,r));
    let miss=r-ray*along;
    let width=radius2+m.x*m.x*dot(r,r);
    let shape=width/(width+dot(miss,miss));
    let lobe=shape*shape*saturate((dot(n,r)+seg.w)*inverseSqrt(dot(r,r)+radius2));
    let gloss=(.035*m.w*m.w+.60*reflector)*lobe;
    let peak=max(dye.r,max(dye.g,dye.b));
    let gel=mix(dye.rgb,sqrt(dye.rgb*peak),.36*wrap);
    // Broaden the bright bands of the gel, preserving spectral nulls.
    let band=smoothstep(vec3f(.04),vec3f(.24),dye.rgb/max(.0001,peak));
    let core=dye.rgb*(1.+wrap*(1.-dye.rgb/max(.0001,peak))*(.81+1.12*band));
    let body=mix(.34,1.76,smoothstep(.15,.55,m.w));
    strips+=power*(gel*diffuse*body+core*gloss);
    continue;
   }
   let incident=dye.rgb*(dye.w*cutoff*cutoff/(d2+seg.w*seg.w));
   let f0=mix(vec3f(.04),pigment,m.y);
   let gloss=pow(saturate(dot(n,normalize(v+l+vec3f(.000001)))),mix(49.,3.,max(m.x,wrap)));
   let diffuse=pigment*(1.-m.y)*saturate((dot(n,l)+wrap)/(1.+wrap));
   var highlight=gloss*nl;
  if(actor){
   let reflected=reflect(-v,n);
   let vr=dot(seg.xyz,reflected);
   let at=clamp((vr*dot(delta,reflected)-dot(delta,seg.xyz))/max(.00001,dot(seg.xyz,seg.xyz)-vr*vr),-1.,1.);
   let point=delta+at*seg.xyz;
   let miss=point-reflected*max(0.,dot(point,reflected));
   let width=seg.w*seg.w+m.x*m.x*dot(point,point);
   let response=width/max(1.e-7,width+dot(miss,miss));
   highlight=max(highlight,response*response*saturate((dot(n,point)+seg.w)*inverseSqrt(dot(point,point)+seg.w*seg.w)));
  }
  let spill=select(0.,cam.policy.w,worldReceiver && all(seg.xyz==vec3f(0.)));
  result+=incident*(diffuse*(1.+spill)+f0*highlight*(.69+1.31*m.z));
  }
 }
 if(cam.actor_light.w>64.){
  // One shared budget for overlapping tubes. Roll off before the scene
  // target and leave self-luminous lenses out of the diffuse pool.
  let cap=mix(.75,2.,reflector);
  let head=max(vec3f(.001),vec3f(cap)-substrate);
  result+=(1.-.85*lit)*strips*head/(head+strips);
 }
 return result;
}

// The studio key, open sky and two grazing lights share one material response
// for skinned crowds, equipment and the local character.
fn subject_lighting(n:vec3f,v:vec3f,ink:vec3f,finish:vec4f,light:vec2f,
                    bounce:vec4f,lampsHere:Incident,fuzz:f32,legacy:bool,actor:f32,hero:f32)->vec3f{
 let facing=clamp(dot(n,v),.004,1.);
 let edge=pow(1.-facing,2.45);
 let key=room[1028];let strength=room[1031].w;
 let day=room[1033].w;
 let balance=room[1035];
 let palette=room[1034].rgb;
 let contact=light.y*mix(.55,1.,bounce.w);
 let hard=1.-smoothstep(.41,.78,finish.x);
 let metal=finish.y;
 let clear=finish.z;
 let f0=mix(vec3f(select(.039,.052,clear>.5)),max(ink,vec3f(.041)),metal);
 let diffuse=ink*(1.-.75*metal);
 let lift=vec3f(.097,.109,.138)+.086+select(.288,(.068+.22*hero)*actor,actor>=0.);
 let studio=palette*(.16+.174*facing)*select(1.,actor,actor>=0.);
 let probe=mix(vec3f(dot(bounce.rgb,vec3f(.238,.687,.075))),bounce.rgb,balance.y);
 let fill=select(probe*balance.x+lift+studio,bounce.rgb+vec3f(.397,.367,.343)*(.42+.58*facing),legacy);
 let gel=mix(vec3f(dot(lampsHere.diffuse,vec3f(.238,.687,.075))),lampsHere.diffuse,balance.y-.13*select(1.,hero,actor>=0.));
 let aim=key.xyz;
 let cosine=dot(n,aim);
 let wrap=.07+fuzz*.141;
 let sunCos=saturate((cosine+wrap)/(1.+wrap))*smoothstep(-.23,.09,cosine);
 let through=.11*fuzz*max(0.,-cosine)*(.31+.86*pow(saturate(-dot(aim,v)),4.));
 let sun=room[1029].rgb*(key.w*light.x);
 let illumination=sun*(sunCos+through)+strength*gel;
 let halfv=normalize(aim+v+vec3f(1.e-7));
 let fres=f0+(1.-f0)*pow(1.-saturate(dot(halfv,v)),5.);
 let width=finish.x*finish.x+.012;
 let spec=brdf(v,aim,n,width)*sunCos;
 let coatSpec=brdf(v,aim,n,max(.06325,width*.693))*sunCos;
 let keyGloss=sun*(fres*spec/(1.+.069*spec)+.044*clear*coatSpec/(1.+.115*coatSpec));
 let gloss=keyGloss+sqrt(strength)*lampsHere.specular;
 let diffuseLight=fill*contact+illumination*(.75+.25*contact);
 let refl=reflect(-v,n);
 let strip=pow(saturate(dot(normalize(vec3f(-v.y,v.x,.73)),refl)),12.);
 let warm=pow(saturate(dot(normalize(vec3f(v.y,-v.x,.46)),refl)),19.);
 let lobes=vec3f(.74,.87,1.24)*strip+room[1029].rgb*warm*1.14;
 let rim=(.56+clear)*f0*lobes*contact;
 let sheen=(.54*ink+vec3f(.083,.103,.124))*fuzz*edge*(fill+illumination)*contact;
 let skyEdge=room[1030].rgb*edge*smoothstep(-.44,.68,n.z);
 if(actor>=0.){
  // The host shades the subject directly into the scene target. Its indirect
  // and rim terms already include contact. Only the merge owns the shoulder.
  let edgeLight=room[1030].rgb*pow(1.-facing,2.42)*smoothstep(-.44,.68,n.z);
  return diffuse*diffuseLight+.59*gloss+sheen+actor*(rim+edgeLight*(.69+.31*hero));
 }
 // Restrict the studio accents to the finish. Keep the rear of a face in shade.
 let spread=mix(.085,.15,day);
 let upper=normalize(v*.62+vec3f(0.,0.,.78)+vec3f(-v.y,v.x,.0)*.43);
 let panel=pow(saturate(dot(upper,refl)),mix(12.,34.,hard));
 let keyPanel=panel*(.038+.72*f0)*(.54+hard)*palette*contact;
 let direct=diffuse*diffuseLight;
 let energy=select(.252+.112*day,.293,legacy);
 return energy*direct+(.59*gloss+rim+keyPanel)*(.88+.54*hard)+.79*sheen+skyEdge*spread;
}
fn display_face(uv:vec2f,clock:f32,warm:bool,px:vec2f)->vec3f {
    let edge=min(uv,vec2f(1.)-uv);
    let border=smoothstep(.011,.059,min(edge.x,edge.y));

    let col=floor(uv.x*27.);
    let shape=sin(clock*2.71+col*.737)+sin(col*.39-clock*1.939);
    let pulse=.5+.5*cos(clock*2.14);
    let wave=.139+(.29+.079*pulse)*abs(.5*shape)+.097*sin(col*3.1-clock);
    let y=abs(uv.y-.5);
    let q=vec2f(27.,17.);
    let node=vec2f(.5)-abs(fract(uv*q)-.5);
    let antialias=clamp(px*q*1.2,vec2f(.025),vec2f(1.));
    let shade=smoothstep(vec2f(.069)-antialias,vec2f(.123)+antialias,node);
    let cell=mix(.63,shade.x*shade.y,1.-smoothstep(.15,.55,max(antialias.x,antialias.y)));
    let levelMask=1.-smoothstep(.0,.053,y-wave*.68);
    let theme=select(mix(vec3f(.13,.21,1.),vec3f(1.,.04,.254),smoothstep(.0,1.,uv.x)),
                     mix(vec3f(1.,.22,.024),vec3f(1.,.63,.092),y*1.92),warm);
    let haze=vec3f(.012,.017,.041)+theme*(.034+.093*max(.0,1.-2.*y));
    let accent=vec3f(.023,.096,.117)*exp2(-1850.*(uv.y-.5)*(uv.y-.5));
    let face=haze+theme*(.063+.331*levelMask)*cell+accent;
    return face*border;
}
// Typed opaque actor pages. The low byte still routes the winner to actorLight.
// One descriptor per (local map, material, finish), with shared texture layers.
const ATELIER_COLOR=array<vec3f,104>(
    vec3f(0.005182,0.006512,0.01033),
    vec3f(0.019382,0.020289,0.03434),
    vec3f(0.036889,0.043735,0.064803),
    vec3f(0.039546,0.066626,0.116971),
    vec3f(0.162029,0.191202,0.238398),
    vec3f(0.47932,0.590619,0.693872),
    vec3f(0.775822,0.791298,0.73791),
    vec3f(0.846873,0.651406,0.351533),
    vec3f(0.693872,0.332452,0.057805),
    vec3f(1.0,0.423268,0.008568),
    vec3f(1.0,0.059511,0.0185),
    vec3f(0.059511,0.791298,1.0),
    vec3f(0.005182,0.270498,0.246201),
    vec3f(0.030713,0.219526,0.076185),
    vec3f(0.141263,0.181164,0.038204),
    vec3f(0.270498,0.64448,0.052861),
    vec3f(0.205079,0.0865,0.270498),
    vec3f(0.064803,0.027321,0.095307),
    vec3f(0.014444,0.040915,0.090842),
    vec3f(0.022174,0.130136,0.371238),
    vec3f(0.341914,0.031896,0.0185),
    vec3f(0.42869,0.127438,0.035601),
    vec3f(0.124772,0.03434,0.019382),
    vec3f(0.327778,0.130136,0.061246),
    vec3f(0.708376,0.287441,0.059511),
    vec3f(0.672443,0.346704,0.184475),
    vec3f(0.496933,0.084376,0.138432),
    vec3f(0.456411,0.3564,0.412543),
    vec3f(0.033105,0.147027,0.238398),
    vec3f(0.107023,0.371238,0.337164),
    vec3f(1.0,0.745404,0.090842),
    vec3f(0.921582,0.152926,0.006049),
    vec3f(0.08022,1.0,0.168269),
    vec3f(0.752942,0.006049,0.014444),
    vec3f(0.057805,0.076185,0.258183),
    vec3f(0.021219,0.056128,0.030713),
    vec3f(0.879622,0.043735,0.006049),
    vec3f(0.514918,0.141263,0.088656),
    vec3f(0.127438,0.246201,0.078187),
    vec3f(0.116971,0.473531,0.191202),
    vec3f(0.040915,0.059511,0.099899),
    vec3f(0.341914,0.066626,0.035601),
    vec3f(0.015996,0.021219,0.039546),
    vec3f(0.08022,0.039546,0.029557),
    vec3f(0.768151,0.386429,0.049707),
    vec3f(0.020289,0.074214,0.040915),
    vec3f(0.168269,0.274677,0.093059),
    vec3f(0.40724,0.3564,0.051269),
    vec3f(0.590619,0.496933,0.093059),
    vec3f(0.072272,0.008023,0.007499),
    vec3f(0.138432,0.012286,0.009721),
    vec3f(0.027321,0.005182,0.006995),
    vec3f(0.445201,0.078187,0.014444),
    vec3f(0.08022,0.250158,0.088656),
    vec3f(0.381326,0.020289,0.029557),
    vec3f(0.033105,0.029557,0.045186),
    vec3f(0.141263,0.0185,0.502886),
    vec3f(0.076185,0.008023,0.250158),
    vec3f(0.141263,0.030713,0.610496),
    vec3f(0.090842,0.088656,0.323143),
    vec3f(0.162029,0.191202,0.496933),
    vec3f(0.031896,0.029557,0.127438),
    vec3f(0.527115,0.194618,0.274677),
    vec3f(0.234551,0.043735,0.084376),
    vec3f(0.270498,0.05448,0.029557),
    vec3f(0.539479,0.300544,0.187821),
    vec3f(0.323143,0.658375,0.775822),
    vec3f(0.059511,0.212231,0.351533),
    vec3f(0.066626,0.031896,0.030713),
    vec3f(0.005182,0.020289,0.171441),
    vec3f(0.799103,0.715694,0.533276),
    vec3f(0.366253,0.313989,0.223228),
    vec3f(0.090842,0.095307,0.184475),
    vec3f(0.084376,0.254152,0.029557),
    vec3f(0.0865,0.693872,0.002732),
    vec3f(0.005605,0.212231,0.337164),
    vec3f(0.009134,0.025187,0.052861),
    vec3f(1.0,0.033105,0.009134),
    vec3f(0.090842,0.030713,0.0185),
    vec3f(0.048172,0.016807,0.012286),
    vec3f(0.296138,0.116971,0.06301),
    vec3f(0.658375,0.304987,0.184475),
    vec3f(0.838799,0.552011,0.309469),
    vec3f(0.017642,0.025187,0.012983),
    vec3f(0.009134,0.016807,0.012983),
    vec3f(0.467784,0.417885,0.242281),
    vec3f(0.502886,0.184475,0.147027),
    vec3f(0.552011,0.552011,0.0),
    vec3f(0.361307,0.198069,0.006995),
    vec3f(0.417885,0.234551,0.003677),
    vec3f(0.55834,0.300544,0.002125),
    vec3f(0.174647,0.376262,0.090842),
    vec3f(0.035601,0.059511,0.027321),
    vec3f(0.132868,0.033105,0.024158),
    vec3f(0.046665,0.016807,0.015209),
    vec3f(0.064803,0.088656,0.130136),
    vec3f(0.009721,0.135633,0.072272),
    vec3f(0.423268,0.266356,0.066626),
    vec3f(0.205079,0.590619,0.539479),
    vec3f(0.238398,0.57758,0.031896),
    vec3f(0.630757,0.462077,0.056128),
    vec3f(0.06301,0.017642,0.144128),
    vec3f(0.019382,0.008568,0.035601),
    vec3f(0.242281,0.14996,0.423268));
const ATELIER_SURFACE=array<vec4f,38>(
    vec4f(0.04,0.67,0.0,0.0),
    vec4f(0.04,0.55,0.09,0.0),
    vec4f(0.86,0.274,0.25,0.0),
    vec4f(0.74,0.318,0.24,0.0),
    vec4f(0.38,0.258,0.64,0.0),
    vec4f(0.17,0.316,0.48,0.0),
    vec4f(0.77,0.231,0.46,0.0),
    vec4f(0.17,0.18,0.72,1.96),
    vec4f(0.14,0.126,0.98,0.14),
    vec4f(0.29,0.384,0.24,0.0),
    vec4f(0.025,0.55,0.145,0.0),
    vec4f(0.016,0.68,0.045,0.0),
    vec4f(0.018,0.73,0.02,0.0),
    vec4f(0.028,0.422,0.36,0.0),
    vec4f(0.04,0.396,0.2,0.0),
    vec4f(0.048,0.426,0.21,0.0),
    vec4f(0.59,0.48,0.032,0.0),
    vec4f(0.06,0.172,0.71,3.8),
    vec4f(0.126,0.15,0.86,0.54),
    vec4f(0.02,0.116,0.8,0.0),
    vec4f(0.34,0.32,0.48,0.0),
    vec4f(0.018,0.49,0.21,0.0),
    vec4f(0.05,0.46,0.092,0.0),
    vec4f(0.58,0.236,0.51,0.0),
    vec4f(0.24,0.24,0.7,0.0),
    vec4f(0.034,0.252,0.71,0.078),
    vec4f(0.027,0.68,0.078,0.0),
    vec4f(0.23,0.135,0.95,0.0),
    vec4f(0.69,0.49,0.05,0.0),
    vec4f(0.98,0.89,0.0,0.0),
    vec4f(0.09,0.113,0.98,0.08),
    vec4f(0.012,0.54,0.11,0.0),
    vec4f(0.34,0.296,0.51,0.0),
    vec4f(0.23,0.294,0.47,0.0),
    vec4f(0.005,0.72,0.035,0.0),
    vec4f(0.48,0.41,0.122,0.0),
    vec4f(0.71,0.436,0.115,0.0),
    vec4f(0.023,0.515,0.14,0.0));
const ATELIER_GRAIN=array<vec2f,38>(
    vec2f(0.06,0.0),
    vec2f(0.19,0.0),
    vec2f(0.075,1.0),
    vec2f(0.095,1.0),
    vec2f(0.047,0.0),
    vec2f(0.05,0.0),
    vec2f(0.067,1.0),
    vec2f(0.008,2.0),
    vec2f(0.012,2.0),
    vec2f(0.08,0.0),
    vec2f(0.24,3.0),
    vec2f(0.22,4.0),
    vec2f(0.32,4.0),
    vec2f(0.17,3.0),
    vec2f(0.145,1.0),
    vec2f(0.27,4.0),
    vec2f(0.16,5.0),
    vec2f(0.0,2.0),
    vec2f(0.008,6.0),
    vec2f(0.01,6.0),
    vec2f(0.069,7.0),
    vec2f(0.148,8.0),
    vec2f(0.254,9.0),
    vec2f(0.055,1.0),
    vec2f(0.072,2.0),
    vec2f(0.017,2.0),
    vec2f(0.205,3.0),
    vec2f(0.01,2.0),
    vec2f(0.135,1.0),
    vec2f(0.15,1.0),
    vec2f(0.008,10.0),
    vec2f(0.11,11.0),
    vec2f(0.19,12.0),
    vec2f(0.16,3.0),
    vec2f(0.29,13.0),
    vec2f(0.064,7.0),
    vec2f(0.095,1.0),
    vec2f(0.162,14.0));
const ARMORY_GRAIN=array<vec2f,58>(
    vec2f(0.06,0.0),
    vec2f(0.19,0.0),
    vec2f(0.075,1.0),
    vec2f(0.095,1.0),
    vec2f(0.047,0.0),
    vec2f(0.05,0.0),
    vec2f(0.067,1.0),
    vec2f(0.008,2.0),
    vec2f(0.012,2.0),
    vec2f(0.08,0.0),
    vec2f(0.24,3.0),
    vec2f(0.22,4.0),
    vec2f(0.32,4.0),
    vec2f(0.17,3.0),
    vec2f(0.145,1.0),
    vec2f(0.27,4.0),
    vec2f(0.16,5.0),
    vec2f(0.0,2.0),
    vec2f(0.008,6.0),
    vec2f(0.01,6.0),
    vec2f(0.069,7.0),
    vec2f(0.148,8.0),
    vec2f(0.254,9.0),
    vec2f(0.055,1.0),
    vec2f(0.072,2.0),
    vec2f(0.017,2.0),
    vec2f(0.205,3.0),
    vec2f(0.01,2.0),
    vec2f(0.019,1.0),
    vec2f(0.15,1.0),
    vec2f(0.008,10.0),
    vec2f(0.11,11.0),
    vec2f(0.19,12.0),
    vec2f(0.16,3.0),
    vec2f(0.29,13.0),
    vec2f(0.064,7.0),
    vec2f(0.095,1.0),
    vec2f(0.162,14.0),
    vec2f(0.019,1.0),
    vec2f(0.012,1.0),
    vec2f(0.037,0.0),
    vec2f(0.019,7.0),
    vec2f(0.002,6.0),
    vec2f(0.0,2.0),
    vec2f(0.001,6.0),
    vec2f(0.0,2.0),
    vec2f(0.0,6.0),
    vec2f(0.0,6.0),
    vec2f(0.0,6.0),
    vec2f(0.001,6.0),
    vec2f(0.0,6.0),
    vec2f(0.018,1.0),
    vec2f(0.022,7.0),
    vec2f(0.0,6.0),
    vec2f(0.0,6.0),
    vec2f(0.031,0.0),
    vec2f(0.024,7.0),
    vec2f(0.0001,6.0));
struct ActorCoat {
 ink:vec3f, finish:vec4f, glow:vec3f, ao:f32, fuzz:f32
}
fn actorMap(layer:i32,uv:vec2f,lod:f32)->vec4f{
 // The two studio atlas layouts put grain and costume packs at different offsets.
 let index=select(select(layer+6,layer-218,layer>=240),layer,room[1026].w<0.);
 if(index>=i32(textureNumLayers(atlas))){return vec4f(.5,.5,.5,1.);}
 return textureSampleLevel(atlas,linear,fract(uv),index,max(0.,lod+8.68));
}
// Bank loads are already sRGB-decoded. Host thresholds and relief channels
// use display codes, while pigment, swatches and lamps use linear radiance.
fn castCodes(rgb:vec3f)->vec3f{
 return select(12.92*rgb,1.055*pow(max(rgb,vec3f(0.)),vec3f(1./2.4))-.055,rgb>vec3f(.0031308));
}
fn actorCoat(s:u32,raw:vec3f,dye:vec3f,tint:vec3f,uv:vec2f,lod:f32,nv:f32,src:vec4f,energy:f32,packed:f32)->ActorCoat{
 var a=ActorCoat(raw*tint,src,vec3f(0.),1.,0.);
 if(s==39u){
  a.glow=a.ink*energy;
  return a;
 }
 if(s>=40u && s<=43u){
  let k=s-40u;
  let metal=array<f32,4>(1.,1.,.9,.3)[k];
  a.finish=vec4f(array<f32,4>(.6,.05,.7,.85)[k],metal,select(.25,.075,k==3u),metal);
  return a;
 }
 if(s==46u){
  // Native tinted tail, exactly opaque only. GS alpha sorting stays on the host.
  let ink=saturate(castCodes(raw)*tint);
  a.ink=ink*ink*(.79+.21*ink);
  let sat=max(tint.r,max(tint.g,tint.b))-min(tint.r,min(tint.g,tint.b));
  a.glow=a.ink*(.17+.93*smoothstep(.02,.31,sat));
  a.finish=vec4f(.325,.42,.31,.42);
  if(tint.g>tint.r+.25 && tint.g>tint.b+.23){
   a.glow+=vec3f(.096,.68,.052)*(.36+.83*castCodes(raw).g);
   a.finish=vec4f(.119,.10,.84,.10);
  }
  return a;
 }
 if(s==48u){a.finish=vec4f(.41,.05,.22,.15);return a;}
 if(s==47u){
  // Explicit lamp material. Keep the lit lens and its authored RGB independent.
  a.finish=vec4f(.21,.10,.61,.10);
  a.glow=unpack4x8unorm(u32(clamp(-packed,0.,16777215.))).rgb*2.;
  return a;
 }
 if(s==44u){a.finish=vec4f(.64,.02,.08,0.);return a;}
 if(s==45u){
  // Optional explicit material for charted props. A negative mask field is
  // never a texture array index. The three bytes contain roughness, metal, coat.
  let f=unpack4x8unorm(u32(max(0.,-packed)));
  a.finish=vec4f(max(.05,f.x),f.yz,max(f.y,f.z));
  return a;
 }
 if(s>=19u && s<=30u){
  let k=min(10u,s-19u);
  let metals=array<f32,11>(.035,.035,.68,.85,.82,.39,.84,.83,.72,.10,.46);
  let widths=array<f32,11>(.52,.47,.334,.299,.36,.23,.244,.29,.27,.25,.24);
  let colors=array<vec3f,11>(
        vec3f(47.,53.,63.),vec3f(28.,30.,37.),vec3f(34.,40.,47.),
        vec3f(74.,86.,100.),vec3f(90.,102.,117.),vec3f(210.,96.,46.),
        vec3f(239.,170.,75.),vec3f(158.,164.,174.),vec3f(84.,93.,104.),
        vec3f(255.,108.,37.),vec3f(204.,86.,34.));
  let chip=colors[k]/255.;
  let paint=select(dye,chip*chip*(.79+.21*chip),all(dye==vec3f(1.)));
  let packedMap=raw/max(dye,vec3f(.000001));
  let flex=k<2u;let lacquer=k==5u||k==10u;
  let chrome=k==3u||k==4u||k==7u||k==8u;
  let grain=select(select(10,11,lacquer),select(12,13,k==0u),flex);
  let detail=actorMap(grain,uv*select(vec2f(18.),vec2f(16.,32.),chrome),lod+4.17);
  let coarse=actorMap(grain,uv*2.7,lod+1.43);
  // Banks are sRGB, the packed occlusion / edge map is authored as data.
  let channels=castCodes(packedMap);
  let local=dot(channels.rg,vec2f(.68,.32));let footprint=exp2(lod);
  let fade=1.-smoothstep(.001,.008,footprint);
  let edge=smoothstep(.71,1.,channels.b)*(1.-smoothstep(.0012,.0057,footprint));
  let wear=.072*(detail.z-.5)+.045*(coarse.z-.5);
  a.ao=mix(1.,.345+.655*local,select(.83,.96,flex));
  a.ink=(paint*(1.+wear*fade)*(.903+.097*channels.r)+vec3f(.0025,.003,.004))*tint;
  let rough=clamp(widths[k]+.103*(.65*detail.w+.35*coarse.w-.5)*fade+.082*(1.-channels.r)-.035*edge,.139,.82);
  a.finish=vec4f(rough,metals[k],select(.37,.84,lacquer),metals[k]);
  if(flex){
   a.fuzz=select(.125,.49,k==0u);a.finish.z=.09;a.ink*=1.17;
  }else{
   a.ink+=select(vec3f(.041,.045,.052),vec3f(.078,.042,.026),lacquer||k==6u)*edge*.49;
   a.finish.y+=.054*edge;a.finish.z+=.105*edge;
  }
  return a;
 }
 if(s>=31u){
  let ink=clamp(castCodes(raw)*mix(vec3f(1.),min(tint,vec3f(1.38)),.43),vec3f(0.),vec3f(1.09));
  a.ink=ink*ink*(.79+.21*ink);
  let hard=select(.276,1.,s==33u||s==35u||s==37u);
  let fabric=select(0.,1.,s==32u||s==34u);
  let top=max(ink.r,max(ink.g,ink.b));
  let value=dot(ink,vec3f(.235,.68,.085));
  let painted=smoothstep(.058,.258,top-min(ink.r,min(ink.g,ink.b)));
  let enamel=painted*hard;
  let neutral=(1.-painted)*smoothstep(.107,.346,value);
  let grain=actorMap(select(10,11,painted>.52||fabric>.1),uv*vec2f(5.3,12.27),lod+3.62);
  let rubber=1.-smoothstep(.033,.236,value);
  let composite=hard*(.17+.29*painted+.36*neutral);
  let metal=clamp(.03+select(.17,.31,s==36u)*neutral+composite*(1.-rubber*.759),.039,.877);
  a.ink=a.ink*(1.031+.093*hard+(grain.z-.5)*.103)+vec3f(.0048,.0058,.0077)*(.68+.74*neutral);
  a.ao=clamp(.949+.042*neutral-.17*rubber,.42,1.);
  a.finish=vec4f(clamp(.473+.078*rubber-.205*neutral-.143*enamel-.046*hard+.127*fabric+.078*(grain.w-.5),.201,.72),
    metal,clamp(.121+.265*neutral+.522*enamel+.18*painted-.26*rubber,.0,.96),metal);
  a.fuzz=fabric*(.06+.376*painted);
  let hot=smoothstep(.42,.79,ink.r-max(ink.g,ink.b));
  let cyan=smoothstep(.26,.65,min(ink.g,ink.b)-ink.r);
  let green=smoothstep(.126,.38,ink.g-max(ink.r,ink.b));
  a.glow=a.ink*max(hot,max(cyan,green*.44))*smoothstep(.62,.95,top)*mix(.49,1.25,hard);
  return a;
 }
 let color=saturate(castCodes(raw)*tint);
 a.ink=color*color*(.79+.21*color);
 if(s==0u){
  let green=smoothstep(.055,.25,color.g-max(color.r,color.b)*.88);
  a.glow=a.ink*max(green,smoothstep(.19,.62,max(color.g,color.b)-color.r))*1.11+green*vec3f(.112,.92,.038);
  // An explicitly painted prop retains the textured finish without a diode.
  if(packed== -5.){a.glow=vec3f(0.);}
  a.finish=vec4f(.325,.42,.31,.42);
 }else if(s==1u||s==7u||s==9u||s==12u){
  a.finish=vec4f(select(.252,.205,s==7u),.73,.45,.73);
  a.ink=a.ink*1.15+.018;
  if(s==9u||s==12u){
   let i=select(0,1,s==12u);
   let pack=actorMap(240+i,uv,lod);
   a.finish=vec4f(.116+pack.g*.396,pack.r*.83,.72,.72);
   a.ao=actorMap(242+i,uv,lod).a;
   a.glow=pack.a*vec3f(1.47,.361,.056);
  }
 }else if(s==6u){a.finish=vec4f(.214,.365,.64,.365);}
 else if(s==2u||s==3u){
  a.finish=vec4f(select(.474,.685,s==3u),.027,.04,0.);
  a.fuzz=select(.16,.58,s==3u);a.ink=a.ink*1.18+vec3f(.006,.006,.009);
 }else if(s==4u||s==18u||s==16u){
  a.finish=vec4f(.64,.012,.04,0.);a.fuzz=1.;a.ink*=vec3f(.94,.89,.83);
 }else if(s==5u){a.finish=vec4f(.109,.018,.94,.94);a.ink*=1.22;}
 else if(s==8u||s==10u||s==11u){
  a.finish=vec4f(.152,.21,.61,.21);a.glow=a.ink*1.04;
  if(s==11u){
   let q=(uv-.5)*201.;let step=vec2f(1.73205,1.);
   let h=(fract(q/step)-.5)*step;let b=(fract(q/step+.5)-.5)*step;
   let cell=abs(select(b,h,dot(h,h)<dot(b,b)));
   let w=clamp(exp2(lod)*201.,.04,.5);
   let mesh=smoothstep(.458-w,.458+w,max(cell.y,dot(cell,vec2f(.866025,.5))))*(1.-smoothstep(.12,.48,w));
   a.glow=vec3f(1.51,.391,.019)*(.29+.88*nv*nv)*(1.-mesh*.42)+vec3f(.47,.208,.028)*exp(-92.*abs(uv.y-.498));
   a.ink=vec3f(.113,.019,.004);a.finish=vec4f(.128,.21,.95,.95);
  }
 }else{a.finish=vec4f(.34,0.,.31,.31);}
 return a;
}


// Studio face charts. Footprint is from the visibility gradients. Direct incident
// highlights are available here. World reflection hits arrive later in gloss.
struct CastFace { n:vec3f,uv:vec2f,style:u32,footprint:f32 }
struct CastFinish { n:vec3f,base:vec3f }
fn st_y(c:vec3f)->f32 {return dot(c,vec3f(.235,.68,.085));}
fn sc_glass(xy:vec2f,v:vec3f,n:vec3f,rough:f32,hits:vec3f,shade:f32)->vec3f {
    let up=normalize(vec3f(.0,.0,1.001)-v*v.z);
    let tangent=cross(up,v);
    let view=vec2f(dot(n,tangent),dot(n,up));
    let offset=clamp(view,vec2f(-.83),vec2f(.83));
    let key=vec2f(.318,.419)-.259*offset;
    let rim=vec2f(-.478,.105)-.21*offset;
    let h=length((xy-key)*vec2f(1.09,.935));
    let g=length(xy-rim);
    let px=clamp(rough*.62,.018,.169);
    let spot=1.-smoothstep(.119-px,.138+px,h);
    let spark=1.-smoothstep(.046-px*.55,.062+px*.57,g);
    let real=normalize(v+.411*tangent*xy.x+.465*up*xy.y+.158*(n-v*dot(v,n)));
    let ray=reflect(-v,real);
    let edge=pow(clamp(dot(ray,up)*.77+.38,.0,1.),2.36);
    let halo=exp2(-h*h*17.);
    let sky=vec3f(.049,.121,.253)*edge+vec3f(.158,.202,.361)*halo;
    let wet=vec3f(2.36,2.38,2.519)*spot+vec3f(.819,1.114,1.65)*spark;
    let environment=min(hits,vec3f(.97))*(.36+.55*edge);
    return (sky+wet+environment)*(.714+.286*shade);
}
fn st_eye(i:CastFace,v:vec3f,m:CastFinish,outp:vec3f,ao:f32,hits:vec3f)->vec3f {
    let n=normalize(i.n);
    let xy=(fract(i.uv)*256.-vec2f(129.15,101.95))/12.20;
    let r=length(xy);
    let angle=atan2(xy.y,xy.x);
    let upper=smoothstep(-.73,.857,xy.y);
    let nv=clamp(dot(n,v),.0,1.);
    let px=clamp(i.footprint*20.98,.001,.34);
    let fine=1.-smoothstep(.013,.079,px);
    let wave=angle+.032*sin(11.*angle)+.013*sin(23.*angle)-.031*r;
    let ribs=sin(43.*wave+4.*r)*sin(wave*72.-r*13.)*.65+sin(93.*wave+4.*sin(4.*r))*.35;
    let grad=sin(10.*angle+.54*sin(3.*angle))*.5+.5;
    let value=.223+.433*grad+.248*fine*ribs;
    let emerald=mix(vec3f(.006,.179,.039),vec3f(.342,.791,.061),value);
    let fiber=(1.34-upper*.943)*(.856+fine*.396*ribs+.164*sin(angle*22.+3.*r));
    let ka=exp2(-275.*(r-.662)*(r-.662))*(.213+.063*grad);
    let kb=exp2(-91.*(r-.731)*(r-.731))*(1.-upper);
    let tissue=emerald*fiber+ka*vec3f(.735,.733,.072)+kb*vec3f(.092,.269,.006);
    let limbus=mix(1.,.049,smoothstep(.796,.973,r));
    let aa=px*.487;
    let aperture=smoothstep(.534-aa,.567+aa,r);
    let pupil=vec3f(.0014,.0021,.0044)+vec3f(.004,.011,.022)*upper;
    let tissueL=mix(pupil,tissue*limbus,aperture);
    let fresnel=pow(1.-nv,3.);
    let contact=1.-smoothstep(.83,1.23,r);
    let liquid=sc_glass(xy,v,n,px,hits,ao);
    let edge=vec3f(.082,.154,.257)*fresnel+vec3f(.096,.147,.206)*(1.-contact);
    let local=mix(vec3f(1.),clamp(outp/max(.031,st_y(outp)),vec3f(.525),vec3f(1.5)),.137);
    return tissueL*(.784+.216*ao)*local+edge+liquid+min(vec3f(.267),outp)*.038;
}
fn at_sclera(i:CastFace,v:vec3f,m:CastFinish,outp:vec3f,ao:f32,hits:vec3f)->vec3f {
    let n=normalize(i.n);
    let nv=clamp(dot(n,v),.0,1.);
    let fresnel=pow(1.-nv,3.);
    let d=i.uv.x;
    let top=smoothstep(.32,.91,i.uv.y);
    let edge=smoothstep(.002,.124,d);
    let distanceShade=smoothstep(.01,.57,d);
    let wet=1.-smoothstep(.0,.018,abs(d-.031));
    let rad=.348+.185*nv+.157*ao+.094*distanceShade;
    let dusk=mix(vec3f(.947,.76,.699),vec3f(.63,.671,.789),top);
    let tint=mix(dusk,vec3f(.971,.97,.901),smoothstep(.0,.64,d));
    let fill=min(outp*.086,vec3f(.121))+tint*rad*.938*(1.-top*(1.-distanceShade)*.38);
    let lid=vec3f(.039,.015,.013);
    let lit=fill+.105*min(hits,vec3f(1.))+vec3f(.038,.062,.105)*fresnel;
    let catchLight=wet*vec3f(.075,.114,.18)*(.1+.9*nv)*(1.-top);
    return mix(lid,lit,.133+.867*edge)+catchLight;
}
fn at_enamel(i:CastFace,v:vec3f,m:CastFinish,outp:vec3f,ao:f32)->vec3f {
    let uv=fract(i.uv)*256.;
    let first=uv.y>119.;
    let lower=select(uv.y>=56.,uv.y<206.,first);
    var u0=uv.x-116.;
    var t=(uv.y-select(38.,56.,lower))/18.;
    if(first){
        u0=select(uv.x-133.,uv.y-133.,lower);
        t=select((uv.y-222.)/20.,(254.-uv.x)/18.,lower);
    }
    let pos=clamp(t,.0,1.);
    let towardLip=select(1.-pos,pos,lower);
    let wave=abs(fract(u0/15.73+.024)-.5)*2.;
    let valley=smoothstep(.84,1.,wave);
    let roll=smoothstep(.09,.86,towardLip);
    let view=clamp(dot(v,m.n),.0,1.);
    let tint=clamp(outp/max(.056,st_y(outp)),vec3f(.64),vec3f(1.34));
    let shade=(.58+.25*ao+.17*view)*(.91+.09*view)*select(1.,.823,lower);
    let diffuse=mix(vec3f(.926,.85,.731),vec3f(.367,.215,.219),roll*.61);
    let enamel=diffuse*shade*(.707+.21*st_y(outp))*(1.-valley*.124);
    let edge=pow(1.-view,3.);
    return enamel*mix(vec3f(1.),tint,.21)+edge*vec3f(.075,.097,.123);
}
fn at_smile(i:CastFace,v:vec3f,m:CastFinish,ao:f32)->vec3f {
    let uv=fract(i.uv)*256.;
    let a=(uv-vec2f(117.,.0))/vec2f(60.,36.);
    let b=(uv-vec2f(192.,219.))/vec2f(62.,36.);
    let p=select(a,b,uv.y>128.);
    let cheek=mix(.41,1.,ao);
    let view=clamp(dot(m.n,v),0.,1.);
    let lower=smoothstep(.49,.975,p.y);
    let y=clamp((p.y-.65)*4.,0.,1.);
    let soft=max(.0,m.n.z)*(.71+.29*view);
    let tongue=smoothstep(-.21,.28,soft-.16+.51*lower)*(.46+.54*y);
    let throat=mix(vec3f(.024,.005,.009),vec3f(.092,.014,.028),view*lower);
    return mix(throat,vec3f(.298,.047,.061),tongue*lower)*cheek;
}
fn sc_nose(uv:vec2f,dye:vec3f)->f32 {
    let q=fract(uv)*256.;
    let region=smoothstep(103.2,105.8,q.x)*smoothstep(66.2,69.1,q.y)*(1.-smoothstep(75.6,77.4,q.y));
    return region*(1.-smoothstep(.114,.351,dye.g))*(1.-smoothstep(.382,.657,dye.r));
}
fn sc_fur(i:CastFace,v:vec3f,m:CastFinish,outp:vec3f,ao:f32,hits:vec3f)->vec3f {
    let k=i.style;
    let nv=clamp(dot(m.n,v),0.,1.);
    let scatter=select(.141,.196,k==18u);
    let front=m.base*(.149+.222*nv+scatter*(1.-nv));
    let lit=outp*.591+front;
    let peak=st_y(lit);
    let trim=1./(1.+max(.0,peak-.301)*.924);
    let tight=pow(1.-nv,3.);
    let sheen=vec3f(.082,.055,.039)*tight;
    let edge=pow(1.-nv,2.4)*smoothstep(-.28,.97,m.n.z);
    var bounce=vec3f(.111,.091,.073);
    if(room[1026].w>=0.){bounce=room[1030u].rgb*.51;}
    let rim=select(.598,1.,k==18u || k==16u);
    let roll=vec3f(1.012,.979,.943)+vec3f(-.049,.011,.087)*smoothstep(.288,.684,peak);
    let fur=lit*trim*roll+sheen+bounce*edge*rim;
    let nose=select(.0,sc_nose(i.uv,m.base),k==4u);
    if(nose<=.001){return fur;}
    let up=normalize(vec3f(.0,.0,1.01)-v*v.z);
    let halfway=normalize(.98*v+.382*up-.158*cross(up,v));
    let key=pow(max(.0,dot(m.n,halfway)),52.);
    let skin=fur*.586+m.base*vec3f(.396,.122,.082);
    let velvet=vec3f(.069,.057,.055)*tight+vec3f(.158,.129,.114)*key;
    let gloss=min(vec3f(.138),hits*.298)*(.33+.67*ao);
    return mix(fur,skin+velvet+gloss,nose);
}
fn st_face(i:CastFace,v:vec3f,m:CastFinish,outp:vec3f,ao:f32,hits:vec3f)->vec3f {
    let k=i.style;
    if(k==5u){return st_eye(i,v,m,outp,ao,hits);}
    if(k==13u){return at_sclera(i,v,m,outp,ao,hits);}
    if(k==15u) {return at_enamel(i,v,m,outp,ao);}
    if(k==17u) {return at_smile(i,v,m,ao);}
    if(k==4u || k==18u || k==16u) {
        return sc_fur(i,v,m,outp,ao,hits);
    }
    return outp;
}

fn shade(id:vec3u,actors:bool,metalOn:bool){
 let p=vec2i(id.xy);let g=textureLoad(gb,p,0);if(tagged(g.w&4095u,128u)!=actors){return;}let z=dist(p);let d=dir(p);let pos=eye()+z*d;
 if(z>=300.){textureStore(radiance,p,vec4f(room[1030].rgb,0.));return;}
 let v=-normalize(d);var n=normal(g,d);let uv=unpack2x16unorm(g.x);
 let slot=g.w&4095u;let lod=f32((g.w>>12u)&16383u)/256.-24.;
 let bolt=tagged(slot,2u);
 let packedRow=u32(pages[slot].gain.a);let worldRole=packedRow>>16u;let row=packedRow&65535u;let tag=1040u+row*5u;let tile=room[tag+3u];
 let opt=room[tag+1u];let basis=room[tag];var st=uv;var cavity=1.;
 if(!actors&&row>0u&&z<100.&&worldRole!=1u){
  if(tile.z>0.&&opt.x>0.){
   let mip=clamp(max(lod+8.68,0.)+log2(tile.z)-.61,0.,max(0.,log2(tile.z*512.)-2.));
   let hx=textureLoad(gb,p+vec2i(1,0),0);let hy=textureLoad(gb,p+vec2i(0,1),0);
   let dx=fract(unpack2x16unorm(hx.x)-uv+.5)-.5;let dy=fract(unpack2x16unorm(hy.x)-uv+.5)-.5;
   let inv=1280./(cam.r.w*z);let u=cam.r.xyz*dx.x-cam.u.xyz*dy.x;let w=cam.r.xyz*dx.y-cam.u.xyz*dy.y;
   // Intersect the ray differentials with the receiver plane before normal perturbation.
   let U=u-cam.f.xyz*dot(u,d);let V=w-cam.f.xyz*dot(w,d);
   let gu=(U-n*dot(U,n))*inv;let gv=(V-n*dot(V,n))*inv;
   let margin=room[tag+2u].w;var limit=1.;
   if(margin< -1048576.){limit=1.-smoothstep(.648,.992,reliefTile(chart(u32(-margin-1.)&1023u),uv,0.).a);}
   let depth=limit*min(opt.x,.051/max(.0001,max(length(gu),length(gv))))*(1.-smoothstep(3.81,5.41,lod+8.68));
   if((hx.w&4095u)==slot&&(hy.w&4095u)==slot&&depth>.0003){
    let delta=-depth*vec2f(dot(v,gu),dot(v,gv))/max(.098,dot(n,v));
    let ray=delta/max(1.,length(delta)/.136);
    var a=0.;var b=1.;
    let steps=clamp(ceil(length(ray)*422.*exp2(-mip)),8.,31.);
    for(var i=1;i<=i32(steps);i++){
     let t=f32(i)/steps;if(t+reliefTile(tile,st+t*ray,mip).z>=1.){b=t;break;}a=t;
    }
    for(var i=0;i<5;i++){let t=(a+b)*.5;if(t+reliefTile(tile,st+t*ray,mip).z>=1.){b=t;}else{a=t;}}
    let push=ray*((a+b)*.5);st=fract(uv+push*smoothstep(vec2f(0.),abs(push)+.0001,min(uv,1.-uv)));
    let h=reliefTile(tile,st,mip);let u2=h.xy*2.-1.;let grad=u2*abs(u2)*138.;
    let curve=depth*(gu*grad.x+gv*grad.y);
    n=normalize(n-curve/max(1.,length(curve)/1.82));n=normalize(n+v*max(0.,.059-dot(n,v)));
    cavity=mix(1.,h.a,saturate(depth/opt.x));
   }
  }
  let coords=select(vec2f(pos.x+pos.y,pos.z),pos.xy,abs(n.z)>.5)*opt.y;
  let grain=textureSampleLevel(atlas,linear,fract(coords),i32(basis.x),clamp(log2(z*abs(opt.y)*.25+.01),0.,6.));
  cavity*=max(.56,1.+opt.z*(grain.z-.5)*1.57);
  n=normalize(n+vec3f((grain.xy-.5)*opt.z,0.));
 }
 var tex=vec4f(1.,1.,1.,3.);
 if(!actors || !tagged(slot,4096u) || (g.w&0x02000000u)==0u){tex=surface(slot,st,g);}
 let kind=select(u32(tex.w),2u,bolt);var m=classes[kind];
 let typed=actors && tagged(slot,4096u);
 let style=(cam.tags[slot>>2u][slot&3u]>>16u)&63u;
 let charted=typed && (g.w&0x02000000u)!=0u;
 let swatch=(g.w>>12u)&8191u;
 let gear=select(actors && (g.z&0x00fffe00u)==0x00ea0000u && (g.z&511u)<421u,charted && swatch<421u,typed);
 let restored=tagged(slot,1073741824u);
 var lampStrength=0.;
 if(gear){
  let address=arrayLength(&room)-842u+2u*select(g.z&511u,swatch,typed);
  let dye=room[address];let layer=room[address+1u];
  var ink=dye.rgb;let ab=saturate((uv-.075)/.85);
  lampStrength=layer.w;
  if(typed){
   if(dye.w>=46. && dye.w<=48.){lampStrength=.41;}
   if(dye.w==53.){lampStrength=.25;}
   if(dye.w==54.){lampStrength=.12;}
  }
  switch u32(dye.w) {
   case 46u:{ink=vec3f(ab,0.);}
   case 47u:{ink=vec3f(0.,ab);}
   case 48u:{ink=vec3f(ab.x,.096*ab.x,ab.y);}
   case 53u:{ink=vec3f(ab.x*.41,ab);}
   case 54u:{
    let xy=abs((uv-.5)/.85);
    let edge=max(xy.x,dot(xy,vec2f(.5,.8660254)));
    ink=select(vec3f(.013,.031,.047),vec3f(.86,.243,.002),edge>.333 && edge<.378);
   }
   case 55u:{ink*=ab.y;}
   case 28u:{ink=vec3f(ab,ab.y*.47);}
   default:{}
  }
  tex=vec4f(ink,tex.w);
  m=vec4f(layer.y,layer.x,layer.z,layer.x*.38);
 }
 if(restored && !actors){
  // Dielectric baked enamel, including its recessed flanges.
  m=vec4f(.389,.072,.336,.064);
 }
 let light=textureLoad(sun,p,0);let bounce=ambient(pos,n);
 // Resolve a typed actor once, before the room material and response paths.
 if(typed){
  let tint=select(unpack4x8unorm(g.z).rgb*(255./128.),vec3f(1.),style==48u);
  let nv=saturate(dot(n,v));
  let footprint=select(lod,f32(g.w>>26u)*.25-16.,charted);
  var a=actorCoat(select(style,39u,charted),tex.rgb,pages[slot].gain.rgb,tint,uv,footprint,nv,m,lampStrength,pages[slot].info.w);
  if(charted){
   var grain=vec2f(0.);
   if(gear){
    grain=ARMORY_GRAIN[u32(room[arrayLength(&room)-842u+2u*swatch].w)];
   }else{
    let key=swatch-512u;
    let layer=ATELIER_SURFACE[key%38u];grain=ATELIER_GRAIN[key%38u];
    a.ink=ATELIER_COLOR[min(103u,key/38u)]*tint;
    a.finish=vec4f(layer.y,layer.x,layer.z,layer.x*.38);a.glow=a.ink*layer.w;
   }
   let local=clamp((uv-.075)/.85,vec2f(0.),vec2f(1.));
   let freq=select(vec2f(5.8),vec2f(1.2,9.2),grain.y==1.);
   let weave=actorMap(select(10,11,grain.y==4.||grain.y==9.),local*freq,footprint+2.77);
   let relief=(weave.z-.5)*grain.x*(1.-smoothstep(.008,.045,exp2(footprint)/.85));
   a.ink*=1.+relief;a.finish.x=clamp(a.finish.x+.38*relief,.09,1.);
   if(grain.y==11.){a.ink*=mix(vec3f(.29,.37,.52),vec3f(1.43,1.31,1.19),local.x);}
   if(grain.y==12.){a.ink=mix(a.ink,vec3f(.34,.251,.092),local.x);}
   if(grain.y==13.){a.ink=mix(mix(a.ink,vec3f(.286,.103,.051),smoothstep(.0,.48,local.x)),vec3f(.735,.476,.286),smoothstep(.36,1.,local.x));}
   if(grain.y==14.){a.ink=mix(a.ink,vec3f(.303,.399,.052),smoothstep(.0,1.,local.x));}
  }
  // Positive gain.w is authored linear self-light per unit pigment. Negative
  // values address one dedicated hero pivot page, shared across all attachments.
  let source=pages[slot].gain.w;
  if(style==48u){a.glow=pictureGlow(pages[slot].info.w,g.z);}
  else if(source>0.){a.glow+=a.ink*source*select(1.,smoothstep(1.2,1.7,max(tint.r,max(tint.g,tint.b)))*(1.-smoothstep(.02,.31,max(tint.r,max(tint.g,tint.b))-min(tint.r,min(tint.g,tint.b)))),style==46u);}
  if(source<=-1. && source>-2049. && pages[slot].info.w!= -5. && !charted && (style==0u || style==33u)){
   let root=u32(-source)-1u;
   if(root<arrayLength(&pages)){
    let rel=pos-pages[root].gain.xyz;
    let distHero=length(rel);let c=castCodes(tex.rgb);
    if(style==33u){
     let ink=c*mix(vec3f(1.),min(tint,vec3f(1.38)),.43);
     let green=smoothstep(.126,.38,ink.g-max(ink.r,ink.b));
     let lens=green*smoothstep(.26,.38,rel.z)*(1.-smoothstep(.89,1.39,distHero));
     let shine=pow(saturate(dot(reflect(-v,n),normalize(vec3f(.46,-.72,.87)))),30.);
     a.glow+=lens*(vec3f(.137,.884,.081)+shine*.981+vec3f(.176,.363,.072)*pow(1.-nv,2.));
     a.finish.x=mix(a.finish.x,.152,lens);a.finish.z=mix(a.finish.z,.906,lens);
    }else{
     if(distHero<1.86 && rel.z>.35){
      let green=smoothstep(.027,.121,c.g-max(c.r,c.b))*smoothstep(.094,.365,c.g);
      let cyan=smoothstep(.16,.47,min(c.b,c.g)-c.r);
      a.glow+=vec3f(.086,.906,.051)*green+vec3f(.04,.47,.69)*cyan;
     }
     if(distHero<1.17 && rel.z>.38){
      let col=sqrt(max(a.ink,vec3f(0.)));
      a.glow+=vec3f(.081,.58,.051)*smoothstep(.021,.102,col.g-max(col.r,col.b))*smoothstep(.092,.259,col.g);
     }
    }
   }
  }
  let f=a.finish;
  let incident=lamps(pos,n,v,a.ink,f.x,f.z,f.y);
  let legacy=room[1026].w<0.;
  let contact=a.ao*light.y*mix(.55,1.,bounce.w);
  let hero=select(0.,1.,(style>0u && style<=31u) || gear);
  let actorWeight=select(select(select(1.,.848,style>=32u && style<=38u),.32,style==0u),0.,charted);
  var result=subject_lighting(n,v,a.ink,f,light.xy*vec2f(1.,a.ao),bounce,incident,a.fuzz,legacy,actorWeight,hero);
  // The deferred probe and key are in winner irradiance units. Convert only
  // reflected energy. Emission and dynamic sources are already scene linear.
  let reflectedScale=select(select(.46,.35,legacy),select(.79,.65,legacy),charted);
  // Subject diffuse, probe and local light already use scene units. The
  // separate mirror resolve retains the original response calibration.
  let subject=tagged(slot,4194304u) && style>0u && style<=30u && !charted;
  let fur=style==4u || style==16u || style==18u;
  if(!subject || fur){result*=reflectedScale;}
  if(charted){
   // The armory returns a default surface, not a wardrobe. Retain the
   // unpainted vertex tone and the daylight-dependent baked term of at_shade.
   let bake=clamp(tint,vec3f(0.),vec3f(1.65));
   let indirect=bake*bake*(.79+.21*bake)*select(.29*clamp(1.1-.435*room[1033].w,.6,1.08),.18,legacy);
   result+=a.ink*(1.-f.y*.75)*indirect*contact;
   // Separate enamel, metal and translucent lens response. The pigment chart
   // remains linear and is never sampled through an sRGB texture again.
   if(gear){
    let finish=u32(room[arrayLength(&room)-842u+2u*swatch].w);
    // Descriptor word 3 is negative only on explicitly selected actor pages.
    // The scattering term belongs to the cyan lens, never the metal housing.
    let lens=pages[slot].info.w== -4.;
    if(lens && finish==49u && swatch==413u){
     let transmission=vec3f(1.,.83,.77);
     result=result*transmission+vec3f(.054,0.,0.);
     a.glow*=transmission;
    }
    if(lens && finish==50u && (swatch==364u || swatch==398u || swatch==411u)){
     result*=vec3f(1.,1.053,.0);
    }
    // Dark leather absorbs blue skylight more strongly than the red enamel.
    if(pages[slot].info.w== -6.){result*=vec3f(.93,.85,1.14);}
    if(pages[slot].info.w== -3.){
     result*=mix(vec3f(.87,.75,.70),vec3f(1.16,.74,.72),light.x);
    }
    if(finish==38u){
     let warm=smoothstep(.009,.058,a.ink.r-a.ink.b);
     result*=mix(vec3f(.94,.86,.82),vec3f(1.16,1.08,.76),warm);
     if(a.ink.r<.001 && a.ink.b>.05){result*=.51;}
    }
    if(finish==40u){result*=vec3f(.60,.44,.38);}
    if(finish==41u){
     let enamel=1.-smoothstep(.015,.025,a.ink.g);
     result*=mix(vec3f(1.14,1.08,.92),vec3f(.51,.52,.45),enamel);
    }
    if(finish==42u && a.ink.b>2.*a.ink.g && a.ink.b>.24){
     let transmission=vec3f(.43,.251,.22);
     result*=transmission;a.glow*=transmission;
    }
    if((finish==44u || finish==45u) && a.ink.r<.001 && a.ink.g>.12 && a.ink.b>a.ink.g){
     // Empirical response of the two cyan armory finishes in the field pairs.
     // Do not feed this transmission to the independent display materials.
     let glass=vec3f(.025,.0275,.047);
     result=glass*(.71+.28*light.y)+result*.021;
     a.glow*=.016;
    }
   }
  }else if(subject){
   // Preserve the base dye and retain the authored lamp independently of the coat.
   if(style==2u){result*=vec3f(.75,.77,.76);}
   if(style>=8u && !fur){result*=vec3f(.88,.94,1.);}
   if(style==24u || style==29u){result.b*=.89;}
   if(style==9u || style==12u){a.glow.b*=1.92;}
  }else if(style>=19u && style<=30u){
   // Preserve the diffuse base of neutral undercoat through the metal response.
   result+=a.ink*contact*max(0.,f.y-.4)*.26;
   if(style==19u || style==20u || style==21u || style==23u){
    result+=a.ink*contact*vec3f(.26,.177,.14);
   }
   if(style==24u || style==29u){
    result*=vec3f(.98,1.,.74);
    // Limit the overhead key on glossy lacquer. Preserve front and side fill.
    result*=1.-.12*smoothstep(.35,.91,n.z);
   }
   if(style==22u){result*=vec3f(1.04,.97,.86);}
  }else if(style==9u || style==12u){
   let diode=smoothstep(.018,.28,a.glow.r);
   result*=mix(vec3f(.89,.844,.815),vec3f(.88,.81,.39),diode);
   let silver=1.-smoothstep(.012,.087,max(a.ink.r,max(a.ink.g,a.ink.b))-min(a.ink.r,min(a.ink.g,a.ink.b)));
   result*=1.+.55*silver*(1.-diode);
   a.glow*=vec3f(1.31,1.39,.76);
  }else if(style==8u || style==10u){
   a.glow*=vec3f(1.52,1.24,.92);
  }
  if(style==11u && !subject){
   // Keep the yellow diode distinct from the white coat glint at grazing angles.
   result*=vec3f(.5,.46,.048);
   a.glow*=vec3f(1.03,1.10,select(.061,.008,pages[slot].info.w== -4.));
  }
  result+=a.glow*select(room[1035].w,1.,hero>0. || legacy || style==48u);
  if(style>0u && style<=18u){
   result=st_face(CastFace(n,uv,style,exp2(lod)),v,CastFinish(n,a.ink),result,a.ao*light.y,.59*incident.specular);
  }
  if(subject && (style==5u || style==13u)){result*=vec3f(.73,.73,.63);}
  // Negative descriptor values are scoped to their material family.
  let role=pages[slot].info.w;
  if(subject && role== -1.){result*=mix(vec3f(.62,.69,.85),vec3f(1.),light.x);}
  if(!subject && role== -1. && style>0u && style<=30u && style!=11u){
   let shade=1.-light.x;
   let cool=smoothstep(.064,.142,bounce.b-bounce.r);
   let direct=smoothstep(.06,.48,dot(incident.diffuse,vec3f(1.)));
   result*=vec3f(1.)+direct*vec3f(.59,.62,.56)-shade*mix(vec3f(.18,.15,.048),vec3f(.63,.48,.38),cool);
  }
  if(role== -4. && style==11u){result.b*=.31;}
  if(role== -2. && style>0u && style<=18u){
   if(style==4u || style==16u || style==18u){
    result*=mix(vec3f(.56,.61,.48+.79*light.x+.42*smoothstep(.06,.14,bounce.b-bounce.r)),
                vec3f(1.12,1.16,1.84),smoothstep(.29,.83,dot(incident.diffuse,vec3f(1.))));
   }
   if(style==5u || style==13u){result*=vec3f(.51,.55,.49);}
   if(style==3u){result+=vec3f(.0174,.016,.014)*contact;}
   if(style==2u){
    let fabric=1.-smoothstep(.012,.10,a.ink.r-a.ink.b);
    result*=mix(vec3f(.85,.85,.92),vec3f(1.),fabric);
    result+=vec3f(.009,.008,.007)*fabric*contact;
   }
  }
  if(cam.actor_light.w>0.){
   result+=flashes(false,p,z,pos,n,v,a.ink,f,result,f.w,select(0.,1.,dot(a.glow,a.glow)>.001),true);
  }
  result*=cam.actor_light.rgb*room[1030].w;
  let overrideCode=select(0u,metalCode(slot),metalOn);
  if(overrideCode!=0u){
   result=metalFinish(result,n,v,pos,n,overrideCode,room[1028].xyz,room[1029].rgb*(room[1028].w*light.x),room[1030].w);
  }
  textureStore(finishOut,p,vec4f(.5+.5*n,f.x));
  let f0=mix(vec3f(.039),max(a.ink,vec3f(.041)),f.y);
  let fresnel=f0+(max(vec3f(1.-f.x),f0)-f0)*pow(1.-nv,5.);
  let coatReflection=contact*(dot(fresnel,vec3f(.235,.68,.085))*(1.-f.x*f.x*.6)+.041*f.z);
  let chartReflection=f.w*(.045+.25*pow(1.-nv,4.))+f.z*(.04+.36*pow(1.-nv,5.));
  let amber=role== -4. && gear && (swatch==364u || swatch==398u || swatch==411u);
  let mirror=select(coatReflection,chartReflection,charted)*reflectedScale*select(select(1.,0.,amber),select(.04,.009,role== -4.),style==11u);
  textureStore(radiance,p,vec4f(result,select(0.,mirror,f.w>.12 && overrideCode==0u)));
  return;
 }
 let bake=select(unpack4x8unorm(g.z).rgb*2.,vec3f(1.),gear);
 // A body whose vertex colours are its paint (the half in the page's row number): the game's own product of picture and colour, else a softened bake.
 let inked=!actors && fract(pages[slot].gain.a)==.5;
 var base=tex.rgb*select(.43+.57*bake,pow(bake,vec3f(2.2)),inked)*cavity;
 // Petals of petals.rs: blue of the corner's colour = how much light comes through here from behind (rims most).
 let petal=!actors && fract(pages[slot].gain.a)==.25;if(petal){base=tex.rgb*(.43+.57*bake.r)*cavity;}
 if(tagged(slot,256u)){
  let relief=sqrt(tex.rgb/max(pages[slot].gain.rgb,vec3f(.0001)));
  base=pages[slot].gain.rgb*(.71+.28*relief.r+.19*relief.g+.18*relief.b);
 }
 let routing=cam.tags[slot>>2u][slot&3u];
 let panel=i32((routing>>14u)&15u)-1;
 var print=tex.rgb;
 var diode=vec3f(0.);
 if(panel>=0 && !actors && textureNumLayers(atlas)>=256u){
  let mirror=vec2f(select(1.,-1.,(routing&262144u)!=0u),1.);
  let repeat=(routing&524288u)!=0u;
  let u0=fract(uv*mirror);
  let hx=textureLoad(gb,p+vec2i(1,0),0);let hy=textureLoad(gb,p+vec2i(0,1),0);
  let dx=(fract(unpack2x16unorm(hx.x)-uv+.5)-.5)*mirror;
  let dy=(fract(unpack2x16unorm(hy.x)-uv+.5)-.5)*mirror;
  let inv=1280./(cam.r.w*z);
  let u=cam.r.xyz*dx.x-cam.u.xyz*dy.x;let w=cam.r.xyz*dx.y-cam.u.xyz*dy.y;
  let U=u-cam.f.xyz*dot(u,d);let V=w-cam.f.xyz*dot(w,d);
  let gu=(U-n*dot(U,n))*inv;let gv=(V-n*dot(V,n))*inv;
  let lens=max(0.,lod+8.68);let mip=max(0.,lens-.87);
  var depth=min(f32((routing>>20u)&127u)*.001,.052/max(.0001,max(length(gu),length(gv))))*(1.-smoothstep(3.2,5.25,lens))*smoothstep(.018,.138,dot(n,v));
  if((hx.w&4095u)!=slot||(hy.w&4095u)!=slot){depth=0.;}
  let delta=-depth*vec2f(dot(v,gu),dot(v,gv))/max(.102,dot(n,v));
  let ray=delta/max(1.,length(delta)/.147);
  var a=0.;var b=1.;
  let steps=clamp(ceil(length(ray)*422.*exp2(-mip)),8.,38.);
  for(var i=1;i<=i32(steps);i++){let t=f32(i)/steps;if(t+textureSampleLevel(atlas,linear,tileUV(u0+ray*t,repeat),panel,mip).z>=1.){b=t;break;}a=t;}
  for(var i=0;i<4;i++){let t=.5*(a+b);if(t+textureSampleLevel(atlas,linear,tileUV(u0+ray*t,repeat),panel,mip).z>=1.){b=t;}else{a=t;}}
  let at=tileUV(u0+.5*(a+b)*ray,repeat);
  let relief=textureSampleLevel(atlas,linear,at,panel,mip);
  let slope=relief.xy*2.-1.;let grad=sign(slope)*slope*slope*138.;
  let curve=(gu*grad.x+gv*grad.y)*depth;
  n=normalize(n-curve/max(1.,length(curve)/2.75));n=normalize(n+v*max(.0,.04-dot(n,v)));
  let dye=sheet(panel,at,lens);print=dye*dye*(.79+.21*dye);cavity=relief.w;
  let lamp=smoothstep(.068,.167,dye.g-dye.r);
  let mode=(routing>>27u)&3u;
  diode=lamp*array<vec3f,4>(vec3f(0.),vec3f(.09,.76,.93)*1.23,vec3f(.03,.54,1.)*.43,vec3f(.057,1.16,1.49))[mode];
  diode+=vec3f(.135,.044,.004)*smoothstep(.14,.46,dye.r-dye.b)*smoothstep(.15,.55,dye.g);
 }
 // Smooth coated metal keeps its low-frequency dye and a small amount of grain.
 if(!actors && worldRole==1u){
  let broad=samplePage(slot,uv,max(lod,-5.)).rgb;
  print=mix(broad,print,.24);
  m.x=max(m.x,.46);
 }
 var material=print*cavity;
 var terrainAO=1.;
 var emitter=vec3f(0.);
 let response=room[tag+2u];
 if(!actors&&row>0u&&room[1026].w>=0.){
  let atlasLod=clamp(lod+7.61,0.,6.);
  let intensity=response.x;
  if(intensity>0.){
   let rect=room[tag+4u];
   var energy=intensity;
   if(rect.z>0.){energy*=mix(.15,1.,reliefTile(rect,st,max(0.,atlasLod-.93)).w);}
   let peak=sqrt(max(print.x,max(print.y,print.z)));
   emitter=print*energy*(.41+.97*smoothstep(.15,.83,peak));
   if(response.z==4.){emitter*=.921+.079*sin(st.y*419.+cam.now.w*6.);}
   if(response.z==5.){emitter*=(.883+.096*sin(cam.now.w*1.34+st.x*5.7+st.y*6.28))*(.3+.68*smoothstep(.15,.83,peak));}
   if(response.z==7.){material*=.157;m.x=max(m.x,.387);m.z*=.226;}
  }else if(response.z==11. || basis.z>.36){
   let srgb=pow(max(print,vec3f(0.)),vec3f(1./2.2));
   let mint=smoothstep(.13,.36,min(srgb.g,srgb.b)-srgb.r)*smoothstep(.63,.9,srgb.g);
   emitter+=mint*vec3f(.036,.58,.841);
  }
  if(response.w< -.5){
   let packed=u32(-response.w-1.);
   let q=reliefTile(chart(packed&1023u),uv,atlasLod);
   let b=reliefTile(chart((packed>>10u)&1023u),uv,atlasLod);
   let earth=response.w< -1048576.;
   let amount=select(max(b.w,.937*smoothstep(.864,.998,q.a)),q.a,earth);
   if(max(q.a,amount)>.005){
    let dye=q.rgb*q.rgb*(.79+.21*q.rgb);
    material=mix(material,dye,q.a);
    terrainAO=mix(1.,.965,amount);
    n=normalize(mix(n,normal(g,d),amount*.94));
    if(earth){emitter*=1.-q.a;}
   }
  }
 }

 let lookup=select(tag,1040u+u32(tile.y)*5u,tile.x== -813.&&n.z>.48);
 let code=u32(room[lookup+2].z);
 let dry=(!actors && row>0u && kind==13u && (code==12u || (code==0u && room[lookup].x==3.)));
 let groundN=n;
 // Mixed planting beds carry a separate soil class. Its top is exposed between
 // the planted islands, so the blade field must not cover these texels.
 let bed=!actors && code==13u && pages[slot].info.w>0. && kind==12u;
 if(bed){
  let low=samplePage(slot,uv,lod+2.6).rgb;
  material=mix(low,tex.rgb,.28);
  n=normal(g,d);
  terrainAO=1.;
 }
 if(!actors&&!bed&&z<18.&&n.z>.48){
  let dx=cam.r.xyz*z*cam.r.w/1280.;
  let dy=cam.u.xyz*z*cam.r.w/1280.;
  let rx=dx-d*dot(dx,n)/min(-.05,dot(n,d));let ry=dy-d*dot(dy,n)/min(-.05,dot(n,d));
  let blades=hv_surface(pos,rx,ry,select(n,normal(g,d),dry),v,StMat(n,material,1.,0.,m.z,m.x),code,i32(room[lookup].x));
  material=blades.base;terrainAO*=blades.ao;n=blades.n;m.z=blades.coat;m.x=blades.rough;
 }
 textureStore(finishOut,p,vec4f(.5+.5*n,m.x));
 let key=room[1028];let k=max(0.,dot(n,key.xyz));let sky=bounce.rgb*(.55+.45*bounce.w);
 let spec=brdf(v,key.xyz,n,m.x*m.x)*(.028+.08*m.y);
 let direct=room[1029].rgb*(k*key.w*light.x);
 let balance=room[1035];let lightfield=lamps(pos,n,v,base,m.x,m.z,m.y);
 let rgb=lightfield.diffuse*base+.59*lightfield.specular;
 let local=mix(vec3f(dot(rgb,vec3f(.238,.687,.075))),rgb,balance.y)*room[1031].w;let layer=coat(n,v,key.xyz,m.x,m.z);
 let y=dot(sky,vec3f(.238,.687,.075));
 // The bake modulates diffuse illumination once. A neutral diffuse grey must remain neutral in shadow.
 let legacy=room[1026].w<0.;
 let paint=select(bake,vec3f(1.),actors);
 let value=dot(paint,vec3f(.238,.687,.075));
 let chroma=mix(vec3f(1.),clamp(paint/max(.113,value),vec3f(.18),vec3f(1.74)),.57);
 let tone=mix(vec3f(1.),chroma*(.41+.59*clamp(value,0.,1.65)),.75);
 let day=room[1033].w;
 let extra=paint*paint*(.79+.21*paint)*(.128*day);
 let ao=light.y*terrainAO*mix(.55,1.,bounce.w);
 let diffuseSky=mix(vec3f(dot(bounce.rgb,vec3f(.238,.687,.075))),bounce.rgb,balance.y);
 let fill=diffuseSky*balance.x+vec3f(.097,.109,.138)+.086*chroma;
 let pigment=select(material,base,tagged(slot,256u)||actors);
 let diffuse=pigment*(1.-.75*m.y);
 let indirect=diffuse*(fill*tone+select(extra,vec3f(0.),actors))*ao;
 let gel=mix(vec3f(dot(lightfield.diffuse,vec3f(.238,.687,.075))),lightfield.diffuse,balance.y);
 let trans=room[tag+2u].y;
 let nl=dot(n,key.xyz);let wrap=.07+trans*.26;
 let scatter=trans*max(0.,-nl)*(.31+.86*pow(saturate(-dot(key.xyz,v)),4.));
 let sunRgb=room[1029].rgb*(key.w*light.x);
 let solar=sunRgb*(saturate((nl+wrap)/(1.+wrap))*smoothstep(-.23,.09,nl)+scatter);
 let irradiance=solar+room[1031].w*gel;
 let glossGain=select(1.,.16,m.w==0.&&m.x>=.78);
 let highlights=(sqrt(room[1031].w)*lightfield.specular+sunRgb*k*(spec*layer.x+layer.y))*glossGain;
 // Restored trim recipes do not depend on the shaded colour. Evaluate them here, where their
 // inputs are live, and carry one term to the end instead of eight values (register pressure).
 var restoreTerm=vec3f(0.);
 if(restored && !actors){
  let recipe=(routing>>27u)&3u;
  if(recipe==0u){
   let enamel=smoothstep(.01,.27,tex.g);
   let white=vec3f(1.,.959,.887)*dot(tex.rgb,vec3f(.238,.687,.075));
   let ambientWhite=vec3f(.38+.99*day)+sky*.36;
   let litWhite=ambientWhite*(.65+.35*ao)+solar*.28;
   let porcelain=vec3f(.183,.169,.154)+white*.95;
   restoreTerm=porcelain*litWhite*(.95+.13*enamel)+.18*highlights;
  }else if(recipe==1u){
   // Luminaire reflectors inherit the surrounding lamp gel. The seals stay dark.
   let aperture=smoothstep(.021,.126,tex.g);
   restoreTerm=aperture*(vec3f(.051,.018,.036)+.30*gel+.115*bounce.rgb);
  }else if(recipe==2u && kind==1u){
   // Thin top lip of the vent. The broad surround uses a separate finish.
   restoreTerm=vec3f(.216,.187,.246)*smoothstep(.35,.91,abs(n.z))*(.53+.47*ao);
  }
 }
 let sunlit=diffuse*irradiance*mix(vec3f(1.),tone,.326)*(.75+.25*ao);
 var color=(indirect+sunlit+.59*highlights)*room[1030].w;
 if(legacy){
  // The dense volume stores full irradiance. Deck paint is half-desaturated enamel.
  let ink=dot(pigment,vec3f(.238,.687,.075));
  let enamel=mix(pigment,vec3f(ink),.50)*(.83+.17*clamp(value,.18,1.52));
  let bright=smoothstep(.15,.55,sqrt(max(.0,ink)));
  let coatColor=enamel*mix(vec3f(.64,.77,.94),vec3f(1.09,1.03,1.),bright);
  let dye=select(coatColor,pigment,actors);
  let baseMetal=select(mix(.72,.24,bright),.63,tagged(slot,536870912u));
  let matte=dye*(1.-.8*baseMetal);
  let occ=ao*(.65+.35*min(value,1.));
  color=matte*bounce.rgb*occ+(matte*lightfield.diffuse*(.72+.28*occ)+.617*lightfield.specular)*(.63+.37*light.x);
 }
 if(!legacy){
  let wet=room[1033].z;
  var cool=mix(vec3f(1.),room[1030].rgb/max(.16,dot(room[1030].rgb,vec3f(.238,.687,.075))),.23);
  // A host volume already carries the sky chroma. Keep the low end of the
  // daylight white balance without tinting probe-lit surfaces a second time.
  if((bitcast<u32>(cam.mk[3].w)&0x02000000u)!=0u){
   cool=vec3f(mix(1.,min(cool.r,min(cool.g,cool.b)),.5));
  }
  let balanceSun=mix(vec3f(.87,.902,.841)*cool,vec3f(.814,.842,1.09),smoothstep(.16,.4,wet));
  color*=mix(vec3f(.56,.59,.56),balanceSun,day);
  // At partial daylight the host retains vertex-baked pools even on shadowed receivers.
  // Interpolation of two independently dimmed sources otherwise squares their falloff.
  if(!actors && day>0. && day<1.){
   let overlap=4.*day*(1.-day);
   let overhead=smoothstep(.35,.91,n.z);
   let sunPanel=room[1029].rgb*(.45+.55*max(key.w,.0));
   let bakedPower=pow(clamp(value,0.,1.77),1.25);
   let reflectedSky=mix(vec3f(1.),sunPanel,.48);
   let diffuseFloor=material*(1.-.6*m.y)*mix(.4,1.,ao);
   color+=overlap*diffuseFloor*overhead*bakedPower*(.196*reflectedSky+.42*bounce.rgb);
  }
  if(!actors && day>.5){
   if(dry){
    // Reconstruct deposited sand with the sun's chroma, not the cool metal balance.
    // The volume's close grains already carry their own highlight and occlusion.
    let open=smoothstep(.35,.85,groundN.z);
    let farBed=smoothstep(5.,12.4,z);
    let warm=mix(vec3f(1.),room[1029].rgb,.52);
    let compensation=mix(vec3f(1.47,1.51,1.52),vec3f(1.69,1.78,1.75),farBed)*warm;
    color*=mix(vec3f(1.),compensation,day*(.59+.41*open));
   }
   if(kind==18u){
    // Use the same probe and direct sky measurements on a folded blade as on
    // solid greenery. Transmitted sunlight belongs to the lit side of a leaf.
    let ambientSky=mix(room[1031].rgb,room[1030].rgb,.5+.5*n.z);
    let pigmentWarm=smoothstep(.015,.26,tex.r-tex.g);
    let transmission=max(trans,.27);
    let leafSun=saturate((nl+.07+.26*transmission)/(1.07+.26*transmission));
    let through=transmission*max(.0,-nl)*(.31+.86*pow(saturate(-dot(key.xyz,v)),4.));
    let greens=material*(fill*tone+extra+.075*ambientSky)*ao;
    let directLeaf=material*(sunRgb*(leafSun+through)+room[1031].w*gel)*(.75+.25*ao);
    let coated=(greens+directLeaf+.18*highlights)*room[1030].w;
    let colorant=mix(vec3f(.87,.774,.511),vec3f(.79,.991,.79),pigmentWarm);
    color=coated*mix(colorant,vec3f(.965),select(0.,.86,code==13u));
    color+=.035*vec3f(1.,.84,.52)*pigmentWarm*(.37+.63*light.x);
   }
   if(kind==10u){color*=mix(vec3f(1.01,1.045,1.003),vec3f(1.08,1.145,.842),smoothstep(.14,.37,wet));}
   if(kind==1u){color*=mix(vec3f(.704,.625,.698),vec3f(1.22,1.34,1.29),smoothstep(.16,.38,wet));}
   if(kind==6u){color*=mix(vec3f(1.),vec3f(.978,.863,.804),smoothstep(.17,.38,wet));}
  }
  if(day<.01){
   let blue=max(0.,gel.b-.52*gel.r);
   let lamp=mix(vec3f(1.),cam.params[2].xyz,.68);
   color+=min(1.5,blue)*(.15*lamp+.12*pigment);
   color*=.76+.24*light.x;
   let rolloff=smoothstep(.01,.12,dot(irradiance,vec3f(.23,.69,.08)));
   color+=vec3f(.004,.003,.001)*rolloff;
   color+=smoothstep(.024,.125,min(print.g,print.b)-print.r)*print*vec3f(.09,.44,.61);
   color*=mix(vec3f(.91,.71,.64),vec3f(.97,1.12,1.045),smoothstep(.28,.92,n.z));
   let energy=dot(irradiance,vec3f(.238,.687,.075));
   let spill=smoothstep(.24,1.15,energy)*smoothstep(.56,.94,n.z);
   if(code!=11u && kind==2u){
    color+=spill*vec3f(.04,.023,.056);
    color+=smoothstep(.022,.09,min(print.g,print.b)-print.r)*spill*vec3f(.08,.38,.52);
   }
   if(code==11u){color*=vec3f(.84,.72,.83);}
   let upward=smoothstep(.64,.97,n.z);
   if(kind==2u){
    let pool=smoothstep(.068,.58,gel.b);
    color+=upward*vec3f(.012,.009,.017)*(.4+.56*pool);
    color*=1.+upward*pool*vec3f(.095,.049,.169);
   }
   if(kind==3u && code==11u){color*=vec3f(.825,.72,.88);}
   if(kind==8u){color=mix(color,vec3f(dot(color,vec3f(.238,.687,.075))),.42)*.59;}
   color+=.023*room[1032].rgb*smoothstep(.4,.99,n.z);
   if(tagged(slot,2048u)){
    let stripe=smoothstep(.04,.09,base.g-base.r);
    color=mix(base*vec3f(.68,.142,.062)+.05*local+.008*sky,base*vec3f(.39,.36,.33)+.025*local,stripe);
   }
  }
  if(code==7u||code==11u){
   let cyan=smoothstep(.035,.165,min(pigment.g,pigment.b)-pigment.r);
   color+=.39*cyan*pigment;
  }
 }else{
  color+=diode;
  if(panel<0 && !actors && !tagged(slot,536870912u)){
   let luminous=smoothstep(.001,.128,pigment.g-pigment.r);
   color+=vec3f(.004,.116,.085)*luminous;
  }
  let teal=smoothstep(.014,.093,min(pigment.g,pigment.b)-pigment.r);
  let mint=smoothstep(.066,.24,pigment.g-pigment.r);
  let copper=smoothstep(.17,.36,pigment.r-pigment.b);
  if(panel>=0){
    // Cool fill in the shadows, more neutral direct enamel on the lit face.
    let level=dot(color,vec3f(.238,.687,.075));
    color*=mix(vec3f(1.04,1.025,1.),vec3f(1.045,1.086,.978),smoothstep(.024,.55,level));
    color*=mix(1.,1.16,smoothstep(.56,1.39,level));
   }else if(!actors && tagged(slot,536870912u)){
    color*=vec3f(.75,.816,.78);
   }
   color*=vec3f(1.024,.986,1.018);
  color=mix(color,color*vec3f(.52,.92,1.)+pigment*vec3f(.018,.67,.87),mint*smoothstep(-.2,.7,n.z));
  color+=teal*vec3f(.014,.081,.099)+copper*vec3f(.09,.03,.004);
 }

 // Admission of light should not depend on the receiver's roughness or occlusion.
 if(kind!=7u){color+=emitter*balance.w;}
 // Negative pointer denotes an optional row-addressed signal profile and its two pole spans.
 let signal=room[1038];
 if(signal.x<0. && row>0u && !actors){
  let guide=vec3f(.044,.481,1.);
  let pulse=.5+.5*cos(cam.now.w*2.79);
  let red=vec3f(1.,.071,.013)*(.43+.85*pulse*pulse);
  let ink=pow(max(vec3f(0.),tex.rgb),vec3f(1./2.2));
  let spans=room[u32(-signal.x)];
  if(spans.x==0.){
   if(row==u32(signal.y)){
    let warm=spans.y>.5;
    let coord=uv*vec2f(1.,select(1.62,1.,warm));
    if(coord.y<1.){
     let face=display_face(coord,cam.now.w*select(.932,.678,warm),warm,vec2f(exp2(lod)));
     color+=face*select(1.,.731,warm)*(1.-smoothstep(.189,select(.36,.51,warm),max(ink.r,max(ink.g,ink.b))));
    }else{color+=ink*vec3f(.853,.186,.381)*smoothstep(.36,.88,ink.r);}
   }
  }else if(row==u32(signal.y)){
   let t=vec2f(abs(fract(uv.x*2.)-.5),abs(fract(uv.y)-.83));
   color+=red*.993*(1.-smoothstep(.012,.036,length(vec2f(max(.0,t.x-.41)*.5,t.y))));
  }else if(row==u32(signal.z)){
   let pole=select(guide,red,abs(pos.y-spans.x)<spans.y || abs(pos.y-spans.z)<spans.w);
   color+=pole*(.027+.87*saturate((ink.g-ink.r)*2.34));
  }else if(row==u32(signal.w) && n.z>.68){
   let guideLens=smoothstep(.018,.083,ink.g-max(ink.r,ink.b));
   color+=guide*1.08*guideLens;
   let deck=smoothstep(.035,.22,ink.r-ink.b);
   color+=print*deck*(.161+.112*light.y)*vec3f(1.,.52,.47);
  }
 }
 if(tagged(slot,8192u)){color+=tex.rgb*cam.params[2].xyz*1.35;}
 
 if(actors){
  let wrap=saturate(dot(n,normalize(vec3f(-.5,-.35,.86)))*.5+.5);
  let fuzz=select(0.,1.,tagged(slot,512u));
  let actorInk=base*(1.+.055*(1.-fuzz));
  color=subject_lighting(n,v,actorInk,m,light.xy,bounce,lightfield,fuzz,legacy,-1.,0.);
  if(gear){
   // Energy belongs to the actual swatch, not the broad emissive class.
   color+=tex.rgb*lampStrength*.62;
  }else if(restored){
   let optic=smoothstep(.025,.146,tex.g-max(tex.r,tex.b));
   let skyShell=room[1030].rgb*(.062+.083*saturate(n.z));
   color+=.5*tex.rgb*(vec3f(.118+.22*day)+skyShell)*(.54+.46*light.y);
   color=mix(color,vec3f(.146,1.3,.039)+.18*tex.rgb,optic);
  }else if(tagged(slot,256u)){
   // Keep the surroundings in the varnish, but preserve the suit dye under it.
   color+=base*(.035+.058*(1.-day))*(.62+.38*light.y);
  }else if(tagged(slot,1024u)){
   let delta=vec2f(abs(uv.x-.5)-cam.params[6].y,uv.y-.5)/cam.params[6].zw;
   let radius=length(delta);
   let optic=1.-smoothstep(.72,.93,radius);
   color=color*(.88+.67*saturate(n.z))+vec3f(.036,.039,.034)*(.54+wrap);
   color*=.48+.52*smoothstep(.96,1.23,radius);
   color*=1.-.86*optic;
   color+=vec3f(.115,1.22,.047)*optic+vec3f(.27,.35,.27)*exp(-6.*dot(delta-vec2f(.17,.17),delta-vec2f(.17,.17)));
  }
 }
 if(tagged(slot,4u)){
  let f=pow(1.-saturate(dot(v,n)),4.);
  let skyglow=pow(saturate(.31+4.*n.y-1.6*n.x),4.);
  let shore=1.-smoothstep(.0,.22,sqrt(tex.r));let foam=pow(saturate(.18+5.9*n.x+2.9*n.y),3.);
  let glint=pow(saturate(dot(normalize(v+key.xyz),n)),210.);
  textureStore(radiance,p,vec4f(vec3f(.067,.144,.123)*(.76+.59*light.x)*(1.-.56*shore)+vec3f(.08,.14,.12)*shore*foam+glint*.7+vec3f(.34,.42,.297)*skyglow+vec3f(.21,.245,.178)*foam,.25+.64*f));return;
 }
 if(tagged(slot,8u)){
  let face=pow(saturate(dot(n,v)),2.2);let lens=pow(saturate(dot(n,normalize(vec3f(-.66,-.42,.64)))),12.);
  textureStore(radiance,p,vec4f(vec3f(.045,.222,.095)*(.26+.75*face)+.103*tex.rgb*face+.064*sky+vec3f(.65,.97,.72)*lens,.26));return;
 }
 if(kind==7u && !gear){
  let peak=max(tex.r,max(tex.g,tex.b));
  let lens=smoothstep(.036,.73,peak);
  let emitted=select(max(emitter*balance.w,tex.rgb*(.47+.66*lens)),tex.rgb*(.24+.32*lens),actors);
  let energy=max(emitted.r,max(emitted.g,emitted.b));
  color=color/(1.+select(1.05,5.2,code==7u)*energy)+emitted;
  if(!actors && row>0u && response.x==0. && !tagged(slot,16u)){
   let green=smoothstep(.032,.21,tex.g-max(tex.r,tex.b));
   let warning=smoothstep(.12,.6,tex.r)*smoothstep(.08,.44,tex.g-tex.b);
   color=mix(color,color*vec3f(.69,.46,.54)+tex.rgb*.051,green);
   color+=vec3f(.41,.235,.009)*warning;
  }
  if(!actors && row==0u){
   let glint=pow(saturate(dot(reflect(-v,n),normalize(key.xyz+v*.45))),15.);
   let dome=.36+.64*smoothstep(-.52,.83,n.z);
   // A dim neutral base in a mixed emissive atlas is housing, not a white lens.
   let aperture=max(smoothstep(.42,.85,peak),smoothstep(.065,.48,peak)*smoothstep(.005,.103,peak-min(tex.r,min(tex.g,tex.b))));
   color=mix(color*.72+tex.rgb*.13,emitted*dome+vec3f(.69,.73,.77)*glint+.16*direct*tex.rgb,aperture);
  }
  if(tagged(slot,16u)){
   let rim=1.-smoothstep(cam.params[0].y,cam.params[0].z,pos.z);
   let core=smoothstep(.24,.96,tex.g);
   let punch=tex.rgb-samplePage(slot,uv,lod+2.55).rgb;
   color=max(vec3f(.0),tex.rgb+.40*punch)*cam.params[1].rgb*(cam.params[1].w+1.12*core)+cam.params[2].rgb*rim*rim*cam.params[2].w+.122*local+cam.params[3].rgb+vec3f(.006,.02,.012);
   let glazing=pow(1.-saturate(dot(n,v)),4.);
   color*=.81+.66*glazing;
   color=vec3f(.009,.043,.024)+color*vec3f(.421,.525,.421);
   let hot=smoothstep(.68,.925,tex.g);
   color+=vec3f(.178,.54,.229)*hot;
   color+=emitter*balance.w*(.128+.80*hot)*core;
   color+=vec3f(.006,.026,.009)*smoothstep(.03,.15,punch.g);
  }
 }
 if(tagged(slot,32u)){let q=abs(bake.xy-1.)*vec2f(1.,1.5);
  let edge=max(q.x,q.y);
  let contour=1.-smoothstep(.71,.91,edge);
  let rim=exp(-abs(edge-.78)*22.);
  color=mix(vec3f(.019,.059,.058),tex.rgb*vec3f(.74,.83,.81),contour);
  color+=vec3f(.066,.32,.195)*rim+local*.13+vec3f(.026,.63,.286)*contour;}
 if(kind==5u && !actors){
  let r=reflect(-v,n);let open=mix(room[1031].rgb,room[1030].rgb,.5+.5*r.z);
  let glint=pow(saturate(dot(r,normalize(key.xyz+v*.48))),23.);
  color+=open*(.021+.33*smoothstep(-.1,.85,r.z))+room[1029].rgb*(1.9*glint);m.w*=.29;
 }
 if(kind==10u){color*=vec3f(1.02,.939,1.064);}
 if(restored && !actors){
  if(((routing>>27u)&3u)==0u){color=mix(color,restoreTerm,.91);}else{color+=restoreTerm;}
 }
 if(!actors && day>.5){
  // Distant glazing sees the open hemisphere across the cavity, not the wall's local AO.
  let distanceFade=smoothstep(42.,116.,z);
  let vertical=1.-smoothstep(.38,.87,abs(n.z));
  let facade=distanceFade*vertical;
  let openSky=room[1030].rgb;
  let edgeLight=room[1029].rgb*(.12+.31*saturate(dot(n,key.xyz)));
  if(kind==6u){
   color+=facade*(openSky*.32+edgeLight*.36)*(.5+sqrt(max(.0,tex.g)));
  }else if(row==0u&&(kind==1u||kind==2u||kind==10u)){
   let glossEdge=select(.13,.31,kind==1u||kind==2u);
   color+=facade*(openSky+edgeLight)*glossEdge*sqrt(max(vec3f(.0),tex.rgb));
  }
 }
 if(kind==18u && day<=.5){color+=.31*tex.rgb*max(0.,-dot(n,key.xyz))*light.x;}
 if(petal){color+=saturate(bake.b*.5)*tex.rgb*(.42*ambient(pos,-n).rgb+.60*room[1029].rgb*(key.w*light.x*max(0.,-dot(n,key.xyz))))*room[1030].w;}
 if(bolt){
  let crown=saturate((n.z-.15)*1.46);
  let glow=saturate(dot(reflect(-v,n),normalize(vec3f(-.32,.82,.22))));
  let chamfer=smoothstep(.14,.66,n.z)*(1.-smoothstep(.85,.96,n.z));
  color=(.042+.047*crown)*vec3f(.61,.89,.98)*(.38+.78*bake)*light.y+.16*local+.023*direct;
  color+=vec3f(.016,.022,.028)*max(0.,dot(n,normalize(vec3f(-.37,.91,.13))))*smoothstep(.31,.82,n.z);
  color+=.098*(tex.rgb-vec3f(.175))*saturate(n.z)*light.y;
  color+=vec3f(.008,.015,.017)*chamfer*pow(glow,1.35)+vec3f(.02,.031,.034)*pow(saturate(n.z),2.)*pow(saturate(dot(v,reflect(-key.xyz,n))),5.);
  // Keep the brushed crown broad. A second sharp coat reflection exposes the segment edges.
  color*=vec3f(.89,.874,.86);
  m.w*=.25;m.z*=.38;
 }
 if(tagged(slot,64u)){
  let ridge=samplePage(slot,uv,lod+2.75).rgb;
  color*=cam.params[5].rgb*vec3f(.86,.849,.859);
  color+=.08*(tex.rgb-ridge)+.066*local;
  let fill=smoothstep(12.,28.,z);
  color*=mix(vec3f(.952,.928,.953),vec3f(1.13,1.14,1.13),fill);
  let grain=fract(52.982*fract(dot(floor(pos.xy*548.),vec2f(.06711056,.00583715))))-.5;
  color+=vec3f(.012,.017,.017)*grain*(1.-smoothstep(8.,18.,z));
  let glint=pow(saturate(dot(reflect(-v,n),normalize(vec3f(-.4,.84,.29)))),12.);
  color+=vec3f(.015,.031,.023)*glint*light.y;
 }
 if(tagged(slot,2147483648u)){
  // Original outcrop fill from the exposed sky, vertex height tint and occlusion.
  let height=clamp((bake.g-.74)/.418,0.,1.);
  let facing=pow(1.-saturate(dot(n,v)),2.);
  let rockFill=vec3f(.238)+mix(room[1031].rgb,room[1030].rgb,.5+.5*n.z)*.194
      +vec3f(.151,.128,.09)*height;
  color+=material*(rockFill*(.79+.21*bounce.w)+room[1034].rgb*facing*(.173+.54*height));
 }
 // Reconstruct a diffuse sky/key bounce before dynamic illumination. Neither the
 // authored fixture energy nor the specular response is subject to this fill.
 if(!actors && !legacy && kind!=7u){
  let facing=smoothstep(-.25,.78,normal(g,d).z);
  let open=mix(.32,1.,ao);
  let sunHue=room[1029].rgb;
  let warm=max(0.,sunHue.r-sunHue.b);
  let daylight=day*max(.0,key.w);
  let keyReturn=daylight*(.062+.195*warm)*sunHue;
  let bakedReturn=.068*paint*paint*mix(vec3f(1.),sunHue,.53);
  let receiver=material*(1.-.7*m.y)*facing*open*room[1030].w;
  // The key and open hemisphere already carry the wet scene tint.
  // Remove the second blue cast on upward, non-emitting receivers.
  let damp=day*smoothstep(.22,.49,room[1033].z)*facing;
  color*=mix(vec3f(1.),vec3f(1.11,1.055,.91),damp);
  color+=receiver*(keyReturn+bakedReturn)*(.62+.38*(1.-light.x));
  if(worldRole==2u){
   color*=mix(1.,.18,smoothstep(.45,.94,abs(normal(g,d).z)));
   m.w*=.24;
  }else if(worldRole==3u && !restored){
   color+=vec3f(.17,.16,.19)*(.56+.44*ao)*smoothstep(.25,.91,abs(n.z));
  }else if(worldRole==4u && !restored){
   // A passive sleeve picks up the local lamp colour, including the white core.
   let luma=dot(gel,vec3f(.238,.687,.075));
   let sheen=smoothstep(.01,.064,pages[slot].gain.g);
   color+=sheen*(.135*gel+vec3f(.20,.17,.19)*min(1.,luma*1.6)+.13*bounce.rgb);
  }else if(worldRole==5u && !restored){
   // Inlaid paint lies on the upper facets. Keep the dark bevel separate.
   let edge=smoothstep(.34,.83,abs(normal(g,d).z));
   color+=edge*vec3f(.142,.147,.179)*(.61+.39*ao);
  }
 }

 if(!actors && light.z>0. && kind!=7u){
  // The key ray already carries the dynamic hit distance. Do not ground emitters.
  color*=1.-light.z*select(.26,.54,key.w<.001)*mix(.68,1.,1.-light.y);
 }
 if(cam.actor_light.w>0.){
  // Diffuse gain is low on reflective sleeves. Derive their finish from the
  // material, independent of atlas slot, distance and level.
  let gain=pages[slot].gain.rgb;
  let reflector=(1.-smoothstep(.15,.55,max(gain.r,max(gain.g,gain.b))))*smoothstep(.35,.61,m.w);
  let lit=select(0.,1.,kind==7u);
  if(cam.actor_light.w>64. && !actors && kind==7u){
   if(response.x==0. && day<.01){
    // A lens class alone does not establish a light source in an unlit room.
    color=mix(color,sky*(.23+.28*tex.rgb),.97);
   }else if(response.x>0. && day>.0){
    // A patterned strip has a lit aperture and a darker separator.
    // Key the extra fill to the printed lens, never to spill received by the separator.
    let aperture=select(1.,smoothstep(.20,.54,max(print.r,max(print.g,print.b))),code==7u);
    let energy=max(color.r,max(color.g,color.b));
    let core=mix(vec3f(.175),.175*color/max(.01,energy),select(0.,.75,code==7u));
    color+=aperture*day*sqrt(energy)*(.68*color/(.12+energy)+core);
    color=color/(1.+.22*max(vec3f(0.),color-1.));
   }else{
    color=color/(1.+.48*max(vec3f(0.),color-.44));
   }
  }
  color+=flashes(!actors,p,z,pos,n,v,pigment,m,color,reflector,lit,false);
 }
 if(actors){color*=cam.actor_light.rgb;}
 if(metalOn){let metalPage=metalCode(slot);if(metalPage!=0u){color=metalFinish(color,n,v,pos,normal(g,d),metalPage,key.xyz,sunRgb,room[1030].w);}}
 let nv=saturate(dot(n,v));let weight=m.w*(.045+.25*pow(1.-nv,4.))+m.z*(.04+.36*pow(1.-nv,5.));
 textureStore(radiance,p,vec4f(color,select(0.,weight,m.w>.12&&kind!=7u)));
}
fn oct(bits:u32)->vec3f{
 let b=vec2f(f32((bits>>12u)&1023u),f32(bits>>22u))*(2./1023.)-1.;
 let z=1.-abs(b.x)-abs(b.y);return normalize(vec3f(select(b,(1.-abs(b.yx))*sign(b),z<0.),z));
}
@compute @workgroup_size(8,8) fn gloss(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy);let k=textureLoad(lit,p,0).w;
 if(k<=0.){textureStore(reflected,p,vec4f(0.));return;}
 let z=dist(p);let d=dir(p);let g=textureLoad(gb,p,0);let finish=textureLoad(finishIn,p,0);let n=normalize(finish.xyz*2.-1.);
 let seed=fract(52.982*fract(dot(vec2f(p),vec2f(.06711056,.00583715))+.082*cam.now.w));
 let a=seed*6.283185;let grain=vec3f(cos(a),sin(a),0.)*fract(seed*41.);
 let rough=select(.003+.144*finish.w*finish.w,.0004,tagged(g.w&4095u,4u));
 let r=reflect(normalize(d),normalize(n+rough*grain));let origin=eye()+z*d+normal(g,d)*.024;
 var rq:ray_query;rayQueryInitialize(&rq,world,RayDesc(1u,3u,.004,75.,origin,r));rayQueryProceed(&rq);
 let h=rayQueryGetCommittedIntersection(&rq);
 var rad=mix(room[1031].xyz,room[1030].xyz,.5+.5*r.z);
 if(h.kind!=0u && h.instance_custom_data!=0u){
  let point=origin+r*h.t;let delta=point-eye();
  let hit=vec2i(wh*.5+vec2f(dot(delta,cam.r.xyz),-dot(delta,cam.u.xyz))*(1280./cam.r.w)/max(.1,dot(delta,cam.f.xyz)));
  rad=vec3f(.12,.071,.036);
  if(all(hit>=vec2i(0))&&all(hit<vec2i(wh))&&tagged(textureLoad(gb,hit,0).w&4095u,128u)){rad=textureLoad(lit,hit,0).rgb;}
 }else if(h.kind!=0u){
  let b=attr[h.primitive_index];let hn=oct(b.w);let point=origin+r*h.t;
  let hit=ambient(point,select(hn,-hn,dot(hn,r)>0.));
  var c=vec3f(.22,.255,.184);
  if((b.w&4095u)==2047u){let q=unpack4x8unorm(b.x).rgb;c=q*q;}else
  if((b.w&2048u)==0u){
   let tag=1040u+select(0u,b.w&4095u,(b.w&4095u)<u32(room[1036].x))*5u;let tile=room[tag+4u];
   let w=h.barycentrics;
   let uv=unpack2x16float(b.x)*(1.-w.x-w.y)+unpack2x16float(b.y)*w.x+unpack2x16float(b.z)*w.y;
   if(tile.z>0.){
    let lod=clamp(1.1+log2(1.+h.t*.134),0.,max(0.,log2(tile.z*512.)-2.));
    let rim=min(.375,.52*exp2(ceil(lod))/(tile.z*512.));
    let t=tile.xy+clamp(fract(uv),vec2f(rim),vec2f(1.-rim))*tile.z;
    c=textureSampleLevel(atlas,linear,t,i32(tile.w),lod).rgb;c=c*c;
   }
  }
  rad=mix(c*(hit.rgb+.19),rad,smoothstep(38.,80.,h.t)*.6);
  let clip=point-eye();let projected=vec2i(wh*.5+vec2f(dot(clip,cam.r.xyz),-dot(clip,cam.u.xyz))*(1280./cam.r.w)/max(.1,dot(clip,cam.f.xyz)));
  if(all(projected>=vec2i(0))&&all(projected<vec2i(wh))&&abs(dist(projected)-dot(clip,cam.f.xyz))<.09){
   rad=mix(rad,textureLoad(lit,projected,0).rgb,.95);
  }
 }
 textureStore(reflected,p,vec4f(rad*k,k));
}
@compute @workgroup_size(8,8) fn aerial(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy)*4+2;let d=dir(p);let z=min(dist(p),260.);
 let distEye=length(d)*z;let key=room[1028];let sky=room[1029].rgb;
 let airData=room[1032];let range=room[1033];
 let view=normalize(d);let mu=saturate(dot(view,key.xyz));
 let phase=key.w*pow(mu,8.)*(.37+.91*pow(mu,25.));
 let radial=1.-exp(-airData.w*(distEye-.48*min(13.,distEye)));
 let far=smoothstep(max(8.,range.x),max(37.,range.y)*1.24,distEye);
 let wet=smoothstep(.18,.42,range.z);
 let marine=wet*(1.-smoothstep(80.,160.,range.x));
 let veil=min(.781,(.875*radial+.31*far)*mix(1.,.39,smoothstep(80.,160.,range.x))+.15*marine*smoothstep(.0,18.,distEye));
 let source=mix(airData.rgb,.401*airData.rgb+.165*room[1030].rgb,marine)*(1.-.41*abs(view.z))+.365*phase*sky;
 let legacy=room[1026].w<0.;let delta=min(select(96.,68.,legacy),distEye)*.125;let decay=exp(-delta*select(airData.w,.0047,legacy));
 var power=1.;var acc=vec3f(0.);
 for(var i=0u;i<8u;i++){
  let t=(f32(i)+.5)*delta;let tc=probe(eye()+view*t);
  var v=vec4f(0.,0.,0.,range.w);
  if(tc.x>=0.){v=textureSampleLevel(bricks,linear,tc+vec3f(0.,0.,.8),0.);}
  let g=exp2(v.rgb*5.)-1.;let y=dot(g,vec3f(.2126,.7152,.0722));
  let lamps=max(vec3f(0.),1.39*g-.39*y)*(.186+.172*smoothstep(.15,3.8,y));
  acc+=(lamps+sky*v.w*(phase*.57+.044*key.w))*power*(.34+.66*smoothstep(1.5,6.1,t));
  power*=decay;
 }
 let rf=cam.mk[3];
 if(rf.z>0.){
  let raw=textureLoad(depth,p,0);
  var amount=0.;
  if(raw>0.){amount=rf.z*saturate((length(d)*cam.params[7].w/max(.0000001,raw-cam.params[10].w)-rf.x)/max(rf.y-rf.x,.001));}
  let bits=bitcast<u32>(rf.w);
  let fc=pow(vec3f(f32(bits&255u),f32((bits>>8u)&255u),f32((bits>>16u)&255u))/255.,vec3f(2.2));
  // [link28 R6] bit 25: the host draws its own volume fog (it supplies the camera-to-surface scattering): no lamp / sky in-scatter here. Bit 26: a film, the game's fog is all the air there is.
  let scatter=select(acc*(1.-decay)*room[1035].z,vec3f(0.),((bits>>25u)&3u)!=0u);
  textureStore(air,vec2i(id.xy),vec4f(fc*amount+scatter,1.-amount));return;
 }
 if(legacy){
  let tint=airData.rgb*vec3f(.59,.53,.42)*(.81+.75*smoothstep(0.,.76,-view.z));
  textureStore(air,vec2i(id.xy),vec4f(tint*(1.-power)+(.48+.23*max(.0,-view.z))*acc*(1.-decay),power));return;
 }
 textureStore(air,vec2i(id.xy),vec4f(source*veil+acc*(1.-decay)*room[1035].z,1.-veil));
}

// High quality terrain volume from the host material program. No scattered geometry.
@group(0) @binding(22) var ap_plates:texture_2d_array<f32>;

struct StMat{n:vec3f,base:vec3f,ao:f32,fuzz:f32,coat:f32,rough:f32}
fn hv_slice(r:vec2f,z:i32,first:i32,wide:bool,lod:f32,guard:f32)->vec4f {
    let n=select(4,2,wide);
    let extent=f32(1024/n);
    let tile=vec2f(f32(z%n),f32((z/n)%n));
    let local=clamp(fract(r)*extent,vec2f(guard),vec2f(extent-guard));
    return textureSampleLevel(ap_plates,linear,(tile*extent+local)/1024.,first+z/(n*n),lod);
}
// Integrate a slanted segment inside one slab. At grazing angles a point
// sample would separate stalks into a row of dots. Use a longer footprint
// along the camera ray only, retaining the silhouette across its width.
fn hv_beam(r:vec2f,z:i32,first:i32,lawn:bool,lod:f32,guard:f32,delta:vec2f,span:i32)->vec4f {
    if(span<2){return hv_slice(r,z,first,lawn,lod,guard);}
    let phase=1./f32(span);
    let step=delta*phase;
    var pos=r+step*.5-delta*.5;
    var acc=vec4f(.0);
    for(var j=0;j<span;j++){
        let cell=hv_slice(pos,z,first,lawn,lod,guard);
        acc+=cell;
        pos+=step;
    }
    let h=acc.a*phase;
    let alpha=1.-pow(max(.0001,1.-h),min(f32(span),2.71));
    return acc*(alpha/max(.0001,acc.a));
}
fn hv_wind(w:vec2f,clock:f32)->vec2f{
    let t=clock*1.72;
    let a=sin(dot(w,vec2f(3.128,-1.132))-t);
    let b=sin(dot(w,vec2f(1.71,2.25))+a*.633-t*1.551);
    return vec2f(.021+.018*a+.0071*b,.009*b+.0021*a);
}
// An orthogonal set of slices gives near-horizontal views their own
// continuous vertical resolution. Z is interpolated along a stalk rather
// than quantised at the intersection of several horizontal planes.
struct HvField{rgba:vec4f,top:f32,seeds:f32,shade:f32}
fn hv_cross(p:vec2f,ray:vec2f,wind:vec2f,lod:f32,photo:bool)->HvField {
    let chooseX=abs(ray.x)>abs(ray.y);
    let direction=select(ray.y,ray.x,chooseX);
    let along=select(p.y,p.x,chooseX);
    let shift=select(wind.y,wind.x,chooseX);
    let stride=select(2.,1.,photo);
    let n=128./stride;
    let a=(along+direction-shift)*n;
    let b=along*n;
    let start=floor(a);
    let limit=min(i32(abs(start-floor(b)))+1,select(47,93,photo));
    let signum=sign(direction);
    let level=clamp(lod+.06,.0,3.8);
    let edge=.60*exp2(ceil(level));
    var sum=vec4f(.0);
    var top=.0;
    var seeds=.0;
    var shade=.0;
    var t=1.;
    for(var k=0;k<limit;k++){
        if(sum.w>.991){break;}
        let y=start-signum*f32(k);
        let plane=clamp(y+.5,min(a,b),max(a,b));
        let reach=(plane-b)/n;
        t=clamp((reach+shift*t*t)/direction,.0,1.);
        t=clamp((reach+shift*t*t)/direction,.0,1.);
        let xy=p+(ray-wind*t)*t;
        let s=fract(select(xy.x,xy.y,chooseX));
        let tile=i32(y*stride)&127;
        let inTile=clamp(vec2f(s*512.,t*128.),vec2f(edge),vec2f(512.,128.)-edge);
        let base=vec2f(f32(tile&1)*512.,f32((tile>>1u)&7)*128.);
        let layer=select(31,23,chooseX)+(tile>>4u);
        let sample=textureSampleLevel(ap_plates,linear,(base+inTile)/1024.,layer,level);
        let color=sample.rgb/max(.001,sample.w);
        let width=clamp(min(y+1.,max(a,b))-max(y,min(a,b)),.0,1.);
        let opacity=clamp(sample.a*width,.0,1.);
        let weight=(1.-sum.w)*select(opacity*(2.-opacity),opacity,photo);
        sum+=vec4f(color,1.)*weight;
        top+=weight*t;
        seeds+=weight*smoothstep(.861,.951,color.b);
        shade+=weight*clamp(.24-.364*t,.0,.22);
    }
    return HvField(sum,top,seeds,shade);
}
fn hv_surface(position:vec3f,st_dx:vec3f,st_dy:vec3f,g:vec3f,v:vec3f,src:StMat,code:u32,grain:i32)->StMat {
    var m=src;
    if(g.z<.48 || textureDimensions(ap_plates).x!=1024u || textureNumLayers(ap_plates)<23u || room[1026].w<0.){return m;}
    let lawn=code==13u;
    let sand=code==12u || (code==0u && grain==3);
    let frost=code==8u && dot(m.base,vec3f(.238,.687,.075))>.232 && m.base.r>.174;
    let crag=(code==16u || code==15u) && grain==1;
    if(!lawn && !sand && !frost && !crag){return m;}
    let dist=distance(eye(),position);
    let footprint=min(max(length(st_dx),length(st_dy)),2.32*min(length(st_dx),length(st_dy)));
    let up=dot(g,v);
    let scale=select(select(1.419,1.627,sand),1.803,lawn);
    let maximum=select(select(.071,.183,sand),.227,lawn);
    let area=select(256.,512.,lawn)/scale;
    let photo=false;
    let far=select(12.4,18.3,photo)*select(.78,1.,lawn);
    let fade=(1.-smoothstep(.55*far,far,dist))*(1.-smoothstep(6.,16.,footprint*area));
    let power=fade*smoothstep(.495,.82,g.z)*smoothstep(.036,.124,up);
    if(power<.007 || dist<.23){return m;}
    let sun=normalize(room[1028].xyz);
    let phase=dot(position.xy,vec2f(.518,1.94));
    let drift=sin(phase)+sin(position.x*2.731-position.y*1.213)+.57*cos(position.y*3.83+position.x*3.71);
    let grove=smoothstep(-1.83,1.207,drift);
    let surface=position.xy/scale;
    let height=maximum*(.67+.397*grove);
    let ray=v.xy*(height/(max(.112,up)*scale));
    let wind=hv_wind(position.xy,cam.now.w)*select(.0,1.,lawn || sand)/scale;
    let first=select(select(21,19,sand),11,lawn);
    let density=mix(.883,1.146,clamp(1.-up,.0,1.));
    let levels=select(16,32,photo);
    let stride=32/levels;
    let stop=select(.979,.993,photo);
    let lod=clamp(log2(max(.931,footprint*area*.511)),.0,3.8);
    let guard=.527*exp2(ceil(lod));
    let sliceWidth=length(ray)*select(256.,512.,lawn)/f32(levels);
    let taps=i32(clamp(ceil(sliceWidth/(1.28+exp2(lod)*.71)),1.,select(3.,7.,photo)));
    let cone=max(.0,log2(max(.01,sliceWidth/f32(taps))*.497));
    let targetLod=max(lod,cone);
    let guardWidth=max(guard,.53*exp2(ceil(targetLod)));
    var sum=vec4f(.0);
    var top=.0;
    var seeds=.0;
    var shade=.0;
    let angled=max(abs(ray.x),abs(ray.y));
    let shift=select(.0,smoothstep(.164,.242,angled),lawn && textureNumLayers(ap_plates)>=39u);
    for(var k=0;k<levels;k++){
        if(shift>=1.){break;}
        if(sum.w>stop){break;}
        let z=31-k*stride;
        let h=(f32(z)+.5)/32.;
        let f=h*h;
        let pos=surface+(ray*h-wind*f);
        let delta=(ray-2.*wind*h)/f32(levels);
        let sample=hv_beam(pos,z,first,lawn,targetLod,guardWidth,delta,taps);
        let opacity=clamp(sample.a*density,.0,1.);
        let weight=(1.-sum.w)*select(opacity*(2.-opacity),opacity,photo);
        let color=sample.rgb/max(.001,sample.w);
        sum+=vec4f(color,1.)*weight;
        top+=weight*h;
        if(lawn || sand){seeds+=weight*smoothstep(.861,.951,color.b);}
        if(weight>.086 && z<26 && photo){
            let t=.1875;
            let sunray=sun.xy*height/scale/max(.37,dot(g,sun));
            let other=hv_slice(pos+t*(sunray-wind*(2.*h+t)),z+6,first,lawn,lod+.41,guard*2.);
            shade+=weight*other.a;
        }
    }
    if(shift>.0){
        let crossed=hv_cross(surface,ray,wind,lod,photo);
        sum=mix(sum,crossed.rgba,shift);
        top=mix(top,crossed.top,shift);
        seeds=mix(seeds,crossed.seeds,shift);
        shade=mix(shade,crossed.shade,shift);
    }
    let cover=sum.a*power;
    if(cover<.003){return m;}
    let material=sum.rgb/max(.001,sum.a);
    let h=top/sum.a;
    let pigment=material.b;
    let cut=material.xy*2.-1.;
    let axis=vec3f(cut,.0);
    let normal=normalize(m.n+select(1.317,1.194,lawn)*(axis-g*dot(axis,g)));
    let facing=normalize(normal+max(.0,.123-dot(normal,v))*v);
    var color=m.base;
    let green=smoothstep(-.02,.08,m.base.g-m.base.r*.85);
    let lum=dot(m.base,vec3f(.238,.687,.075));
    if(lawn){
        let young=mix(vec3f(1.57,1.37,.696),vec3f(1.384,1.69,.583),green);
        let mature=mix(vec3f(.314,.293,.154),vec3f(.139,.344,.234),green);
        let tip=clamp(-.314+(pigment-.39)*1.537+h*1.871,.0,1.);
        color=max(m.base,vec3f(lum*.24))*mix(mature,young,tip)*(.718+.404*grove);
        let head=seeds/sum.a;
        color=mix(color,vec3f(1.,.844,.34)*(.27+lum*.6),head);
        let light=clamp(-dot(v,sun),.0,1.);
        color+=max(color,vec3f(.02))*light*light*h*1.533;
        m.fuzz+=.106*cover;
    }else if(sand){
        let golden=clamp(.54*h+smoothstep(.087,.425,h)*.52,.0,1.);
        let stone=mix(vec3f(.478,.371,.342),vec3f(1.334,1.22,1.089),pigment);
        color*=mix(stone,vec3f(1.49,1.235,.71),golden);
        color+=vec3f(.132,.073,.023)*seeds;
        m.fuzz+=.217*cover*h;
    }else{
        let scaleRock=clamp(.68*material.b+1.31*h,.0,1.);
        color*=mix(vec3f(.49,.428,.431),vec3f(1.36,1.314,1.217),scaleRock);
        if(frost){
            color=mix(color,m.base*vec3f(1.182,1.233,1.45),.52);
            m.fuzz+=.171*cover;
        }
    }
    let veil=select(select(select(.91,.514,frost),.89,sand),1.,lawn);
    let weight=smoothstep(.03,.94,cover)*veil;
    m.n=normalize(mix(m.n,facing,weight));
    m.base=mix(m.base*select(1.,.693+.307*(1.-power),lawn),color,weight);
    m.ao*=clamp(1.-.35*shade*power-.34*weight*(1.-smoothstep(.061,.517,h)),.53,1.);
    m.coat=mix(m.coat,select(.054,.146,frost),weight);
    m.rough=mix(m.rough,select(.801,.593,frost),weight);
    return m;
}
