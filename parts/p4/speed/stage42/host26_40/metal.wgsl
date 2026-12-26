// [link25 R2] Port of the engine's PC Metal look for R&C3 (rac-rs engine/viewer/metal_finish.wgsl `metal_finish`, with
// metalfx.wgsl `metal_world` / `metal_ggx` / `metal_lum`; R&C3 knobs rac3/metal_mat.rs LOOK_KNOBS, engine defaults
// metalenv.rs `knobs`). R&C3's METAL_TEXTURES has no mirror entries and the engine's default soft path sends every other kind
// through `metal_finish`, so that is the function ported. Per page slot a 4-bit code from the host (Renderer::set_page_metal):
// bits 0..2 = kind (0 none, 1 polished, 2 mirror, 3 brushed, 4 painted = engine kind + 1), bit 3 = subdued (engine
// SUBDUED_FLAG). Code 0 = the caller never enters `metalFinish`: the picture of every page without a code is unchanged.
// cam.mk: [0] zenith (linear RGB, w > 0 = sky set), [1] horizon (linear RGB, w = reflection strength 0..1 = the player's Metal
// reflections slider / 100), [2] ground (linear RGB = engine `metal_ground()` squared), [3] unused.
// Not ported (stated, not hidden): the 6-face sky cube (three host colours instead, mixed by elevation), its blur lobe, the
// screen-space cone (`metal_cone`, previous-frame scene along the ray) and the dynamic-light highlights; the sun-map sky
// visibility is replaced by one first-hit ray query along the reflection (flags opaque | terminate on first hit, mask 3 as the gloss pass; hit within 75 = sky closed), the screen-blurred surroundings
// (`metal_local`) by the pixel's own lit colour.
fn metalCode(slot:u32)->u32{
 if(slot>=2048u){return 0u;}
 return (cam.metal[slot>>5u][(slot>>3u)&3u]>>((slot&7u)*4u))&15u;
}
fn mkLum(c:vec3f)->f32{return dot(c,vec3f(.2126,.7152,.0722));}
// metal_world: the sky above (gamma = sqrt of the linear host colours, horizon to zenith by elevation), the ground below, squared.
fn mkWorld(r:vec3f,rough:f32)->vec3f{
 let ground=sqrt(max(cam.mk[2].rgb,vec3f(0.)));
 var sky=ground;
 if(cam.mk[0].w>0.){sky=mix(sqrt(max(cam.mk[1].rgb,vec3f(0.))),sqrt(max(cam.mk[0].rgb,vec3f(0.))),saturate(r.z));}
 let below=1.-smoothstep(-.30-rough*.3,.02,r.z);
 let c=mix(sky,ground,below);
 return c*c;
}
fn mkGgx(n:vec3f,v:vec3f,l:vec3f,rough:f32)->f32{
 let ndl=dot(n,l);
 if(ndl<=0.){return 0.;}
 let h=normalize(l+v);let ndh=max(dot(n,h),0.);let ndv=max(dot(n,v),1e-3);
 let a=max(rough*rough,1e-3);let a2=a*a;let q=ndh*ndh*(a2-1.)+1.;
 let d=a2/(3.14159265*q*q);let kk=(rough+1.)*(rough+1.)/8.;
 let vis=.25/((ndl*(1.-kk)+kk)*(ndv*(1.-kk)+kk));
 return min(d*vis*ndl,16.);
}
// base = the pixel's lit linear colour; n shading normal, gn geometric normal (ray origin offset), sun = the key light the
// pixel receives (direction key.xyz, linear colour incl. shadow), exposure = the scale `color` carries (room[1030].w).
fn metalFinish(base:vec3f,nIn:vec3f,v:vec3f,pos:vec3f,gn:vec3f,code:u32,key:vec3f,sun:vec3f,exposure:f32)->vec3f{
 let kind=(code&7u)-1u;
 // R&C3 LOOK_KNOBS roughness (polished .6, mirror .05 engine default, brushed .7, painted .85); engine metalness defaults.
 var roughs=array<f32,4>(.6,.05,.7,.85);var metals=array<f32,4>(1.,1.,.9,.3);
 let materialRough=clamp(roughs[min(kind,3u)],.02,1.);let metalness=metals[min(kind,3u)];
 var n=nIn;if(dot(n,v)<0.){n=-n;}
 let ndv=clamp(dot(n,v),1e-3,1.);
 let brushed=kind==2u;let painted=kind==3u;
 let lum=mkLum(base);
 let tint=clamp(base/max(lum,.02),vec3f(0.),vec3f(2.));
 let strength=clamp(cam.mk[1].w,0.,1.);
 let coat=select(metalness,.25*metalness,painted);
 let recess=1.-smoothstep(.018,.28,lum);
 let rough=clamp(materialRough+select(0.,.12,brushed)+select(0.,.045,painted)+.12*recess*.5,.08,.96);
 var lin=base;
 if(strength>0.){
  let r=reflect(-v,n);
  let room=base;
  var rq:ray_query;rayQueryInitialize(&rq,world,RayDesc(5u,3u,.004,75.,pos+gn*.024,r));rayQueryProceed(&rq);
  let vis=select(1.,0.,rayQueryGetCommittedIntersection(&rq).kind!=0u);
  var env=room;var refLight=room;
  if(vis>0.){env=mix(room,mkWorld(r,rough),vis);refLight=mix(room,mkWorld(n,1.),vis);}
  let eyeFade=pow(1.-ndv,5.);let gloss=1.-rough;
  let f0=mix(.04,.52,coat);let f=mix(f0,max(f0,gloss),eyeFade);
  let angle=mix(.45,.85,eyeFade);
  let weight=clamp(f*angle*gloss*strength,0.,.68);
  let refLum=max(mkLum(refLight),.025);
  let hue=mix(vec3f(1.),tint,clamp(coat*.6*(1.-eyeFade),0.,1.));
  let reflectance=min(env/refLum,vec3f(2.));
  lin=mix(base,lum*hue*reflectance,weight);
 }
 let spec=mix(vec3f(.04),tint*clamp(sqrt(lum)*1.3+.2,.3,1.),coat);
 lin+=spec*(sun*exposure*mkGgx(n,v,key,max(rough,.08))*.8)*.31830989;
 if((code&8u)!=0u){lin=mix(base,lin,.5);}
 return max(lin,vec3f(0.));
}
