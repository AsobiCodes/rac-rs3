// What touches the water: the wake behind a swimmer, a boat or an enemy, and the rings where something meets it. The rows come from the
// engine (viewer/waterfx/touch.rs) once a picture. `heroWater` is the ONE function of every water shader: xy = slope to add to the
// wave's (the normal is (-slope, 1)), z = white cover 0..1 for `heroFoam`. p.z = the height of the still plane, foot = world size of a pixel.
struct HeroWater{count:vec4f,wake_box:vec4f,ring_box:vec4f,trail:array<vec4f,96>,rings:array<vec4f,128>}
@group(1) @binding(0) var<uniform> hero:HeroWater;
const HW_LIFE:f32=2.6;
fn hwNoise(x:vec2f)->f32{
 let a=floor(x);let f=x-a;let t=f*f*(3.-2.*f);
 var h=vec4u(vec4i(vec4f(a.x)+vec4f(0.,1.,0.,1.)))*1597334677u+vec4u(vec4i(vec4f(a.y)+vec4f(0.,0.,1.,1.)))*3812015801u;
 h=(h^(h>>vec4u(16u)))*2246822519u;h=(h^(h>>vec4u(13u)))*3266489917u;
 let v=vec4f(h>>vec4u(8u))*(1./16777216.);let m=mix(v.xy,v.zw,vec2f(t.y));return mix(m.x,m.y,t.x);
}
fn hwHash(i:vec2f,k:u32)->vec4f{
 let a=(vec4u(vec4i(i32(i.x)))*1597334677u)+(vec4u(vec4i(i32(i.y)))*3812015801u)+(vec4u(0u,1u,2u,3u)+k)*974634777u;
 var h=(a^(a>>vec4u(16u)))*2246822519u;h=(h^(h>>vec4u(13u)))*3266489917u;
 return vec4f(h>>vec4u(8u))*(1./16777216.);
}
// One layer of single bubbles, `f` cells a metre, `dens` = how many cells hold one: a thin bright rim, faint inside.
fn hwBubbles(p:vec2f,f:f32,dens:f32,foot:f32,k:u32)->f32{
 let x=p*f;let i=floor(x);let h=hwHash(i,k);if(h.w>=dens){return 0.;}
 let r=.16+.24*h.z;let d=length(x-(i+.5+(h.xy-.5)*(1.-2.*r)))/r;let aa=max(foot*f/r,.12);
 return (1.-smoothstep(1.-aa,1.+aa,d))*(.35+.65*smoothstep(.45,.95,d));
}
// Foam = bubbles in three sizes, crowded along threads that tear as the foam dies (amount 0..1), under them a thin film. Where a pixel
// is wider than the bubbles: their mean.
fn hwCover(p:vec2f,t:f32,foot:f32,amount:f32)->f32{
 let m=saturate(amount);let q=p+vec2f(-.11*t,.07*t);
 let warp=vec2f(hwNoise(q*1.9),hwNoise(q*1.9+vec2f(31.7,4.1)))-.5;
 let a=1.-abs(2.*hwNoise(q*2.7+warp*1.6)-1.);
 let b=1.-abs(2.*hwNoise(vec2f(q.x*.8+q.y*.6,q.y*.8-q.x*.6)*6.3+warp*3.1)-1.);
 let web=saturate(.8*smoothstep(.97-.5*m,1.,a)+.6*smoothstep(.98-.35*m,1.,b));
 let d=saturate(m*(.12+1.1*web));let near=1.-smoothstep(.02,.07,foot);
 var fine=0.;
 if(near>0.){
  let w=q+warp*.05;
  fine=max(hwBubbles(vec2f(w.x*.921-w.y*.389,w.x*.389+w.y*.921),17.,d*.8,foot,0u),hwBubbles(vec2f(w.x*.623-w.y*.783,w.x*.783+w.y*.623),33.,d,foot,7u));
  fine=max(fine,.8*hwBubbles(vec2f(w.x*.174-w.y*.985,w.x*.985+w.y*.174),61.,min(1.,d*1.3),foot,13u));
  fine=min(1.,.3*web*m+.05*m+.75*fine);
 }
 return .85*min(1.,m*4.)*mix(.42*d,fine,near);
}
fn hwRings(p:vec3f,foot:f32)->vec3f{
 var s=vec3f(0.);
 for(var k=0u;k<u32(hero.count.y);k++){
  let a=hero.rings[2u*k];let b=hero.rings[2u*k+1u];
  if(abs(p.z-a.z)>.3){continue;}
  let dv=p.xy-a.xy;let d=length(dv);let x=(d-a.w)/b.y;
  // A heavy splash leaves foam inside its ring.
  if(b.w>0.){s.z+=b.w*(1.-smoothstep(.25*a.w,.85*a.w,d));}
  if(abs(x)>3. || d<1.e-4){continue;}
  let sl=b.x*(cos(2.4*x)-.83*x*sin(2.4*x))*exp(-x*x)*clamp(b.y/(foot*2.),0.,1.);
  s+=vec3f(dv/d*sl,.7*b.z*exp(-x*x*4.));
 }
 return s;
}
// Two arms open behind the mover at Kelvin's angle, choppy water between them, foam just behind it and along the arms. The stretches of
// the path are blended (foam: the most, slope: the weighted mean), so a turn leaves no seam.
fn hwWake(p:vec3f,foot:f32,t:f32)->vec3f{
 var sl=vec2f(0.);var wsum=0.;var foam=0.;var mid=0.;
 for(var k=0u;k+1u<u32(hero.count.x);k++){
  let ab=hero.trail[2u*k+1u];if(ab.w<=0.){continue;}
  let a=hero.trail[2u*k];let dz=abs(p.z-a.z);if(dz>2.){continue;}
  let b=hero.trail[2u*k+2u];
  let e=b.xy-a.xy;let el=max(dot(e,e),1.e-6);
  let tr=dot(p.xy-a.xy,e)/el;let hh=saturate(tr);
  let bd=p.xy-(a.xy+e*hh);let dd=dot(bd,bd);
  let reach=ab.x+max(a.w,b.w)*2.2+1.5;if(dd>reach*reach){continue;}
  let age=mix(a.w,b.w,hh);let v=clamp(mix(ab.z,hero.trail[2u*k+3u].z,hh),0.,8.);
  let str=ab.w*(1.-smoothstep(.8,2.,dz))*smoothstep(.3,2.,v);
  let life=saturate(1.-age/HW_LIFE);let r=sqrt(dd);
  let half=ab.x+age*min(.35*v,2.2);let wid=.13+.11*age;
  // No round caps: no wake ahead of the mover, no rings where it went slowly.
  let over=max(max(-tr,tr-1.),0.)*sqrt(el);let cap=1.-smoothstep(0.,.2+.25*half,over);
  let fade=life*life*str*cap;let away=select(bd/max(r,1.e-4),vec2f(0.),r<1.e-4);
  let x=(r-half)/wid;let x2=(r-half*.55)/(wid*.8);
  let keep=clamp(wid/(foot*2.),0.,1.);let g=exp(-x*x);let g2=exp(-x2*x2);
  let arms=(cos(2.4*x)-.83*x*sin(2.4*x))*g+.45*(cos(2.4*x2)-.83*x2*sin(2.4*x2))*g2;
  let wk=(g+g2+.05)*fade*keep;
  sl+=away*arms*1.4*fade*keep*wk;wsum+=wk;
  mid=max(mid,(1.-smoothstep(half*.35,half*.85,r))*fade*keep);
  let core=1.-smoothstep(ab.x*.6+age*.2,ab.x*1.6+age*.45,r);
  foam=max(foam,(core*.9*exp(-age*.9)+exp(-x*x*4.)*.8*exp(-age*.6))*life*str*cap);
 }
 sl/=max(wsum,1.e-4);
 let fine=1.-smoothstep(.08,.16,foot);
 if(mid*fine>0.){sl+=(vec2f(hwNoise(p.xy*3.1+vec2f(t*1.7,0.)),hwNoise(p.xy*3.1+vec2f(7.3,-t*1.7)))-.5)*.5*mid*fine;}
 return vec3f(sl,foam);
}
fn heroWater(p:vec3f,foot:f32,t:f32)->vec3f{
 var s=vec3f(0.);
 if(hero.count.x>1. && all(p.xy>hero.wake_box.xy) && all(p.xy<hero.wake_box.zw)){s+=hwWake(p,foot,t);}
 if(hero.count.y>0. && all(p.xy>hero.ring_box.xy) && all(p.xy<hero.ring_box.zw)){s+=hwRings(p,foot);}
 if(s.z>.004){s.z=hwCover(p.xy,t,foot,s.z);}
 return s;
}
// White of the foam in the room's own light, less coloured than the light.
fn heroFoam(n:vec3f)->vec3f{
 let l=.4*room[1030].rgb+.3*room[1029].rgb*room[1028].w*(.35+.65*saturate(dot(n,room[1028].xyz)));
 return mix(vec3f(dot(l,vec3f(.2126,.7152,.0722))),l,.15)*1.1+vec3f(.015);
}
