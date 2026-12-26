// Match the existing scene target encoding, before ordered effects or display grade.
// Input is Renderer.linear. Do NOT apply this conversion to Renderer.colour.
fn encode_for_scene_target(rgb:vec3f)->vec3f {
 let x=max(rgb,vec3f(0.));
 let soft=min(x,vec3f(.316))+.684*(1.-exp(-max(x-.316,vec3f(0.))/.684));
 let peak=max(.001,max(x.r,max(x.g,x.b)));
 return pow(soft*mix(vec3f(1.),.88+.12*x/peak,smoothstep(.35,2.4,peak)),vec3f(1./2.2));
}
@group(0) @binding(16) var<storage,read> film:array<vec4f>;
@group(0) @binding(17) var<storage,read> atmosphereData:array<vec4f>;
struct Frame{eye:vec4f,r:vec4f,u:vec4f,f:vec4f,now:vec4f,prev:vec4f,params:array<vec4f,12>,tags:array<vec4u,512>,policy:vec4f}
fn tagged(slot:u32,bits:u32)->bool{return (cam.tags[slot>>2u][slot&3u]&bits)!=0u;}
@group(0) @binding(0) var<uniform> cam:Frame;
const wh=vec2f(2560.,1440.);
fn eye()->vec3f{return cam.eye.xyz+cam.r.xyz*cam.now.x;}
fn dir(p:vec2i)->vec3f{
 let q=(vec2f(p)+.5-cam.now.yz-wh*.5)*cam.r.w/1280.;
 return cam.f.xyz+cam.r.xyz*q.x-cam.u.xyz*q.y;
}
@group(0) @binding(1) var depth:texture_depth_2d;
@group(0) @binding(2) var lit:texture_2d<f32>;
@group(0) @binding(3) var gloss:texture_2d<f32>;
@group(0) @binding(4) var air:texture_2d<f32>;
@group(0) @binding(5) var linear:sampler;
@group(0) @binding(6) var output:texture_storage_2d<rgba16float,write>;
@group(0) @binding(7) var current:texture_2d<f32>;
@group(0) @binding(8) var previous:texture_2d<f32>;
@group(0) @binding(9) var next:texture_storage_2d<rgba16float,write>;
@group(0) @binding(10) var display:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(11) var gb:texture_2d<u32>;
@group(0) @binding(12) var blur:texture_storage_2d<rgba16float,write>;
@group(0) @binding(13) var bloom:texture_2d<f32>;
@compute @workgroup_size(8,8)fn bright(@builtin(global_invocation_id) id:vec3u){
 let p=vec2f(id.xy)*4.+2.;var sum=vec3f(0.);
 for(var j=-2;j<=2;j++){for(var i=-2;i<=2;i++){
  let off=vec2f(f32(i),f32(j));let c=textureSampleLevel(lit,linear,clamp((p+off*4.)/wh,vec2f(.001),vec2f(.999)),0.).rgb;
  let m=max(c.x,max(c.y,c.z));sum+=max(0.,m-.51)*c/max(.1,m)*exp(-.26*dot(off,off));
 }}
 textureStore(blur,vec2i(id.xy),vec4f(sum/10.43,1.));
}
@group(0) @binding(15) var hdrOut:texture_storage_2d<rgba16float,write>;
fn dist(p:vec2i)->f32{let z=textureLoad(depth,p,0);return select(400.,cam.params[7].w/max(.0000001,z-cam.params[10].w),z>0.);}
// The haze lies on a grid of a quarter of the picture, each texel painted for the depth of one pixel (`aerial`: 4 i + 2). Read by plain
// filtering, the last pixels of every outline took the haze of the sky or the far ground behind it: a bright or dark rim in steps of
// four pixels. So a texel counts by how close its depth is to the pixel's own; where none of the four fits, the ring round them helps.
fn airTap(i:vec2i,z:f32,share:f32)->vec4f{
 let q=clamp(i,vec2i(0),vec2i(textureDimensions(air))-1);
 let x=(min(dist(q*4+2),260.)-z)/(.1*z+.3);
 return vec4f(share/(1.+x*x*x*x)+share*1.e-6,vec3f(vec2f(q),0.));
}
fn airAt(p:vec2i,depthHere:f32)->vec4f{
 let z=min(depthHere,260.);let at=(vec2f(p)-2.)*.25;let base=vec2i(floor(at));let f=at-floor(at);
 var sum=vec4f(0.);var weight=0.;
 for(var j=0;j<2;j++){for(var i=0;i<2;i++){
  let t=airTap(base+vec2i(i,j),z,select(1.-f.x,f.x,i==1)*select(1.-f.y,f.y,j==1));
  sum+=textureLoad(air,vec2i(t.yz),0)*t.x;weight+=t.x;
 }}
 if(weight<.25){
  let help=.25*(1.-smoothstep(.05,.25,weight));
  for(var j=-1;j<3;j++){for(var i=-1;i<3;i++){
   let off=vec2f(f32(i),f32(j))-f;
   let t=airTap(base+vec2i(i,j),z,help*exp(-.7*dot(off,off)));
   sum+=textureLoad(air,vec2i(t.yz),0)*t.x;weight+=t.x;
  }}
 }
 return sum/max(weight,1.e-12);
}
@compute @workgroup_size(8,8)fn resolve(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy);let uv=(vec2f(p)+.5-cam.now.yz)/wh;let z=dist(p);
 let c=textureLoad(lit,p,0);var r=textureLoad(gloss,p,0);
 if(c.w>0.){
  for(var i=0u;i<4u;i++){
   let step=array<vec2i,4>(vec2i(1,2),vec2i(-2,1),vec2i(-1,-2),vec2i(2,-1))[i];
   let s=p+step;
   r+=textureLoad(gloss,s,0)*saturate(1.-abs(dist(s)-z)*6.);
  }
 }
 var fog=airAt(p,z);
 let raw=c.rgb*(1.-c.w*.48)+r.rgb*c.w/max(.0001,r.w);
 let g=textureLoad(gb,p,0);let n=unpack4x8snorm(g.y).xyz;
 var rim=0.;var shadow=0.;var detail=vec3f(0.);
 for(var i=0u;i<8u;i++){
  let step=array<vec2i,8>(vec2i(1,0),vec2i(-1,0),vec2i(0,1),vec2i(0,-1),vec2i(3,3),vec2i(-3,-3),vec2i(3,-3),vec2i(-3,3))[i];
  let s=p+step;let other=textureLoad(gb,s,0);let dz=dist(s)-z;
  let dn=1.-abs(dot(n,unpack4x8snorm(other.y).xyz));
  rim+=max(0.,dn-.065)*saturate(1.-abs(dz)*8.);
  shadow+=smoothstep(.017,.07,-dz)*(1.-smoothstep(.11,.35,-dz));
  detail+=textureLoad(lit,s,0).rgb;
 }
 let slot=g.w&4095u;
 if(tagged(slot,8388608u) && tagged(slot,4096u)){
  fog=paintedAir(dir(p),z,fog);
 }
 var edge=vec3f(.0);
 var contact=0.;
 if(tagged(slot,64u)){
  for(var i=0u;i<8u;i++){
   let a=f32(i)*.785398;
   let off=vec2f(cos(a),sin(a));
   let s=p+vec2i(off*clamp(72./z,3.,18.));
   let id=textureLoad(gb,s,0).w&4095u;
   if(tagged(id,2u)&&abs(dist(s)-z)<.56){contact+=.125;}
  }
 }
 if(c.w>.001&&!tagged(slot,4u)){
  edge=vec3f(.021,.028,.027)*min(1.6,rim)*(.35+.65*abs(n.z));
 }
 var glow=vec3f(0.);if(cam.f.w>0.&&cam.policy.z<.5){glow=textureSampleLevel(bloom,linear,uv,0.).rgb*.282;
 for(var j=0u;j<8u;j++){
  let theta=f32(j)*.785398;
  glow+=textureSampleLevel(bloom,linear,clamp(uv+vec2f(cos(theta),sin(theta))*15./wh,vec2f(.0015),vec2f(.9985)),0.).rgb*.032;
 }
 }
 if(tagged(slot,2u)){
  edge*=smoothstep(.11,.58,abs(n.z))*.72;
  shadow+=max(0.,.73-abs(n.z))*1.9;
 }
 let sharpen=clamp(c.rgb-detail*.125,vec3f(-.036),vec3f(.036));
 let polished=tagged(slot,64u)||tagged(slot,2u);
 edge*=1.-saturate(6.*contact);
 let sharp=select(.18,.093,polished||tagged(slot,16u));
 let occ=select(.132,.195,polished);
 var hdr=max(vec3f(0.),(raw+edge+sharp*sharpen)*max(.33,1.-occ*shadow-.98*contact))*fog.w+fog.rgb+glow;
 // Forward actors receive the room fog and the common grade, without the
 // second screen-space cavity, contour and reflection darkening of static walls.
 if(tagged(slot,128u) && tagged(slot,4096u)){
  hdr=max(vec3f(0.),c.rgb+r.rgb*c.w/max(.0001,r.w))*fog.w+fog.rgb+glow;
 }
 // Photometric compensation for indirect light in the mid-distance haze.
 let zone=cam.params[11].y;let amount=cam.params[11].z;
 if(amount>0.&&!tagged(slot,128u)){
  let fill=smoothstep(.55*zone,zone,z)*(1.-smoothstep(zone,2.1*zone,z));
  let foreground=1.-smoothstep(.42*zone,.7*zone,z);
  hdr*=1.+amount*(fill-.34*foreground);
 }
 // Negative alpha is actual water coverage. The background depth often belongs to sky.
 if(c.w<0.){hdr=c.rgb+glow;}
 textureStore(hdrOut,p,vec4f(max(vec3f(0.),hdr-glow),1.));
 if(cam.f.w==0.){return;}
 if(cam.policy.z>.5){textureStore(output,p,vec4f(hdr,z));return;}
 let lo=film[0];let hi=film[1];let exposure=film[2].x;
 var scene=encode_for_scene_target(max(hdr-glow,vec3f(0.)))+.49*glow;
 if(film[2].w>.5 && z>51. && c.w!=0.){
  let span=smoothstep(51.,152.,z);
  let dark=1.-smoothstep(.028,.193,scene.b);
  let neutral=1.-smoothstep(.024,.123,abs(scene.r-scene.g));
  let old=dark*neutral*(1.-smoothstep(.007,.064,scene.b-scene.g));
  scene=mix(scene,scene*vec3f(.46,.51,.73)+vec3f(.082,.154,.253)*span,.904*old*span);
 }
 scene+=film[2].z*vec3f(.16,-.054,.316)*max(.0,scene.g-max(scene.r,scene.b));
 let y=dot(scene,vec3f(.238,.687,.075));let rad=uv-.5;
 let gain=mix(1.,exposure,smoothstep(.0,.92,z))+.025-film[2].y*dot(rad,rad);
 let value=max(vec3f(0.),mix(vec3f(y),scene,hi.a)*mix(lo.rgb,hi.rgb,smoothstep(.072,.553,y))*gain);
 let lum=dot(value,vec3f(.231,.697,.072));let luma=max(.008,lum);
 let bright=smoothstep(.226,.871,luma);let peak=max(value.x,max(value.y,value.z));
 let dye=mix(mix(vec3f(.876,.896,.989),vec3f(1.),smoothstep(.04,.31,luma)),vec3f(1.039,1.013,.984),bright);
 let falloff=1.-.161*smoothstep(.032,.42,dot(rad,rad));
 let density=mix(.91,1.035,smoothstep(.041,.276,luma));
 let base=(value*dye*density+clamp(luma*.054-.001,-.002,.007))*falloff;
 let clear=1.-smoothstep(.067,.37,luma);
 let glint=smoothstep(.4,.96,peak);
 let veil=glow/(1.+glow*2.7);
 let near=1.-smoothstep(3.2,31.,z);
 let scattered=veil*mix(.038,.013,near)*(1.-.86*glint);
 let graded=mix(base,vec3f(dot(base,vec3f(.23,.69,.08))),glint*.072)+vec3f(.0031,.0026,.0048)*clear*.68+scattered;
 let stock=pow(max(vec3f(0.),graded/.212),vec3f(lo.a))*.212;
 let t=min(stock,vec3f(.704))+.296*(1.-exp(-max(stock-.704,vec3f(0.))/.296));
 textureStore(output,p,vec4f(t,z));
}
@group(0) @binding(14) var velocity:texture_2d<f32>;
fn filtered(id:vec3u)->vec4f{
 let p=vec2i(id.xy);let c=textureLoad(current,p,0);let z=dist(p);
 let delta=textureLoad(velocity,p,0).xy+cam.prev.yz-cam.now.yz;
 let uv=(vec2f(p)+.5+delta)/wh;
 // Five bilinear samples approximate a Catmull-Rom history reconstruction.
 let f=fract(uv*wh-.5);let base=uv*wh-f;
 let w0=f*(-.5+f*(1.-.5*f));let w1=1.+f*f*(-2.5+1.5*f);
 let w2=f*(.5+f*(2.-1.5*f));let w3=f*f*(.5*f-.5);
 let center=w1+w2;let mid=base+w2/center;
 let a0=textureSampleLevel(previous,linear,mid/wh,0.);
 let h0=textureSampleLevel(previous,linear,vec2f(base.x-1.,mid.y)/wh,0.);
 let h1=textureSampleLevel(previous,linear,vec2f(base.x+2.,mid.y)/wh,0.);
 let h2=textureSampleLevel(previous,linear,vec2f(mid.x,base.y-1.)/wh,0.);
 let h3=textureSampleLevel(previous,linear,vec2f(mid.x,base.y+2.)/wh,0.);
 let h=(a0*center.x*center.y+(h0*w0.x+h1*w3.x)*center.y+(h2*w0.y+h3*w3.y)*center.x)/(center.x+center.y-center.x*center.y);
 let a=textureLoad(current,p+vec2i(1,0),0).rgb;let b=textureLoad(current,p-vec2i(1,0),0).rgb;
 let d=textureLoad(current,p+vec2i(0,1),0).rgb;let e=textureLoad(current,p-vec2i(0,1),0).rgb;
 let hi=max(c.rgb,max(max(a,b),max(d,e)));let lo=min(c.rgb,min(min(a,b),min(d,e)));
 // The history holds distances seen from the last eye. Compared with today's, a quick turn of a camera that circles the hero
 // failed the test in patches (the eye itself moves): those lost their smoothing for as long as the turn lasted, and small
 // bright things there, the crests on water first, stood out sharper and brighter until the camera stood still again.
 let was=select(z,dot(eye()+dir(p)*z-cam.params[7].xyz,cam.params[10].xyz),cam.prev.w>1.5);
 let valid=cam.prev.w>0.&&all(uv>vec2f(0.))&&all(uv<vec2f(1.))&&abs(h.w-was)<max(.055,z*.009);
 let color=mix(c.rgb,clamp(h.rgb,lo-.012,hi+.012),select(0.,.69,valid));
 textureStore(next,p,vec4f(color,z));
 return vec4f(color+.085*clamp(c.rgb-.25*(a+b+d+e),vec3f(-.061),vec3f(.061)),1.);
}
@compute @workgroup_size(8,8)fn taa(@builtin(global_invocation_id) id:vec3u){textureStore(display,vec2i(id.xy),filtered(id));}
@compute @workgroup_size(8,8)fn linearAA(@builtin(global_invocation_id) id:vec3u){textureStore(hdrOut,vec2i(id.xy),max(vec4f(0.),filtered(id)));}

// A placed item receives camera fog and lamp scattering, but the
// environment-only marine veil does not belong to its paint. Keep the
// shared scattering contribution from the original aerial pass.
fn paintedAir(d:vec3f,z:f32,airSample:vec4f)->vec4f{
 let airData=atmosphereData[1032];let extent=atmosphereData[1033];
 let fade=smoothstep(80.,160.,extent.x);
 let marine=smoothstep(.18,.42,extent.z)*(1.-fade);
 if(marine<=0. || atmosphereData[1026].w<0.){return airSample;}
 let distanceEye=length(d)*z;let view=normalize(d);
 let key=atmosphereData[1028];
 let mu=saturate(dot(view,key.xyz));
 let phase=key.w*pow(mu,8.)*(.37+.91*pow(mu,25.));
 let radial=1.-exp(-airData.w*(distanceEye-.48*min(13.,distanceEye)));
 let far=smoothstep(max(8.,extent.x),max(37.,extent.y)*1.24,distanceEye);
 let base=(.875*radial+.31*far)*mix(1.,.39,fade);
 let wet=min(.781,base+.15*marine*smoothstep(0.,18.,distanceEye));
 let dry=min(.781,base);
 // A different fog mode or an occlusion boundary may occupy this sample.
 // Use the ordinary resolved value there.
 if(abs((1.-airSample.w)-wet)>.006){return airSample;}
 let sun=.365*phase*atmosphereData[1029].rgb;
 let amount=1.-.41*abs(view.z);
 let marineColor=.401*airData.rgb+.165*atmosphereData[1030].rgb;
 let sky=mix(airData.rgb,marineColor,marine)*amount+sun;
 let add=(airData.rgb*amount+sun)*dry-sky*wet;
 return vec4f(max(vec3f(0.),airSample.rgb+add),saturate(airSample.w+wet-dry));
}
