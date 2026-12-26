// The chart's galaxy as a body: a disc of gas, dust and single stars around a bright bulge, seen by the same camera as `seen` in travel.rs.
// Units of the floor (core 0, 0, 0). The text follows field.wgsl and bodies.wgsl in one module.
@group(0) @binding(5) var arms:texture_2d<f32>;   // square roots of: light of the arms, dust, red gas, old warm stars
@group(0) @binding(6) var puffs:texture_3d<f32>;  // cloud noise: billows, their finer octaves, round cells, fine cells
@group(0) @binding(7) var wrap:sampler;
@group(1) @binding(0) var haze:texture_2d<f32>;   // the marched gas at half size: light, what passes through
const RIM=1386.;
const TOP=88.;
const EYE_H=280.19;
const BEND=20.;
struct Look { cam:vec3f, way:vec3f }
/// The ray of a design point; its length is the distance `z` of `seen`.
fn look(p:vec2f)->Look{
 let e=g.eye;let f=930.*e.z;
 let horizon=177.+e.w-e.y*0.17;
 return Look(vec3f(e.x,1030.-e.y,EYE_H),vec3f((p.x-640.)/f,-1.,(horizon-p.y)/f));
}
fn turn()->f32{return g.clock.x*0.0075;}
fn spun(p:vec3f)->vec3f{return vec3f(rotate(p.xy,turn()),p.z);}
struct Gas { light:vec3f, thick:f32 }
/// Gas and dust at `q` (turned with the disc). `size` = how much of the floor a picture point covers there.
fn gas(q:vec3f,size:f32)->Gas{
 let r=length(q.xy);
 let lod=max(0.,log2(size*0.74));
 let slow=textureSampleLevel(puffs,wrap,vec3f(q.xy,r*0.4)/690.,0.);
 let n=textureSampleLevel(puffs,wrap,q*vec3f(1.,1.,1.5)/247.,max(0.,log2(size*0.26)));
 let out_=saturate(r/RIM);
 let b=length(q*vec3f(1.,1.,1.55));
 // The bulge is a body of its own, thicker than the disc.
 let bulge=vec3f(1.25,0.80,0.45)*(exp(-b/40.)*0.0420+exp(-b/120.)*0.0040);
 let deep=mix(7.,11.,out_);
 let lift0=(slow.r-0.5)*mix(12.,52.,out_)+(n.g-0.5)*16.;
 if abs(q.z-lift0)>deep*3.4+2.{return Gas(bulge,0.);}
 let k=textureSampleLevel(puffs,wrap,(q*vec3f(1.,1.,1.4)+n.xyz*17.)/71.,max(0.,log2(size*0.9)));
 // The pattern leans and frays with the height, so that nothing stands like a curtain.
 let bent=q.xy+(n.xy-0.5)*(14.+0.9*abs(q.z))+(k.xy-0.5)*(7.+0.8*abs(q.z));
 let s=textureSampleLevel(arms,filt,bent/(2.*RIM)+0.5,lod);
 let m=s*s;
 var billow=n.r*0.34+n.b*0.22+k.r*0.24+k.b*0.20;
 // The finest threads, only where a picture point is small enough for them.
 let close=1.-smoothstep(0.55,1.7,size);
 if close>0.{
    let j=textureSampleLevel(puffs,wrap,(q*vec3f(1.,1.,1.3)+k.xyz*9.)/22.,max(0.,log2(size*2.9)));
    billow+=close*((j.r-0.5)*0.30+(j.b-0.55)*0.24);
 }
 let lift=lift0+(k.r-0.5)*5.;
 let h=q.z-lift;
 let sheet_=exp(-h*h/(deep*deep));
 let soft=exp(-h*h/(deep*deep*2.2));
 let carved=smoothstep(0.40,0.68,billow+m.g*0.12);
 let thick=(m.g*(0.20+2.1*carved)*sheet_+0.05*m.r*soft*carved)*0.150;
 // Light of the core reaches the clouds past the lane that lies nearer to it.
 let inward=normalize(q.xy+vec2f(0.01,0.))*-24.;
 let near=textureSampleLevel(arms,filt,(bent+inward)/(2.*RIM)+0.5,lod+0.6);
 let open=exp(-1.9*near.g*near.g*sheet_);
 let warmth=exp(-r/330.);
 let young=mix(vec3f(0.20,0.34,1.30),vec3f(0.05,0.50,1.35),saturate(slow.b*1.7-0.45+0.25*out_));
 let violet=mix(young,vec3f(0.60,0.15,1.10),saturate((slow.g-0.50)*3.6)*0.70);
 var light=violet*m.r*(0.25+1.0*m.r)*(0.22+1.5*carved*carved)*soft*(0.40+0.60*open)*0.086;
 light+=vec3f(1.55,0.10,0.30)*m.b*(0.25+1.6*k.b*carved)*sheet_*0.080;
 light+=mix(vec3f(0.42,0.34,0.95),vec3f(1.20,0.72,0.40),exp(-r/360.))*m.a*soft*(0.35+0.65*open)*0.0105;
 light+=bulge;
 // Dust lit from inside.
 light+=thick*open*(vec3f(1.25,0.50,0.20)*warmth*0.62+violet*0.05);
 return Gas(light,thick);
}
const EATS=vec3f(0.72,1.02,1.36);
/// What lies between the distances `a` and `b` of a ray: light and what passes.
fn march(l:Look,a:f32,b:f32,steps:i32,jitter:f32,size:f32)->array<vec3f,2>{
 var got=vec3f(0.);var pass_=vec3f(1.);
 let fall=min(l.way.z,-0.0004);
 // Short steps in the middle of the disc, long ones above and below it.
 let far=asinh((l.cam.z+fall*a)/BEND);
 let near=asinh((l.cam.z+fall*b)/BEND);
 let ds=(far-near)/f32(steps);
 let len=length(l.way);
 for(var i=0;i<steps;i++){
    let s=far-(f32(i)+jitter)*ds;
    let z=(BEND*sinh(s)-l.cam.z)/fall;
    let dz=BEND*cosh(s)*ds/-fall*len;
    let v=gas(spun(l.cam+l.way*z),size*z);
    let gone=exp(-v.thick*dz*EATS);
    got+=pass_*v.light*dz*(0.5+0.5*gone);
    pass_*=gone;
    if pass_.g<0.01{break;}
 }
 return array<vec3f,2>(got,pass_);
}
/// Where a ray is inside the disc: x > y = never.
fn inside(l:Look)->vec2f{
 if l.way.z>-0.0004{return vec2f(1.,0.);}
 let a=max(1.,(TOP-l.cam.z)/l.way.z);
 let b=(-TOP-l.cam.z)/l.way.z;
 let d=dot(l.way.xy,l.way.xy);let h=dot(l.cam.xy,l.way.xy);
 let q=h*h-d*(dot(l.cam.xy,l.cam.xy)-RIM*RIM);
 if q<=0.{return vec2f(1.,0.);}
 return vec2f(max(a,(-h-sqrt(q))/d),min(b,(-h+sqrt(q))/d));
}
fn world_size(px:f32)->f32{return px/(unit()*930.*g.eye.z);}
@fragment fn smoke(@builtin(position) pos:vec4f)->@location(0) vec4f{
 let l=look(pixel(pos.xy*2.));
 let r=inside(l);
 if r.x>=r.y{return vec4f(0.,0.,0.,1.);}
 let cell=vec2u(pos.xy)&vec2u(1u);
 let jitter=(f32(cell.x*2u+cell.y*3u-cell.x*cell.y*4u)+0.5)*0.25;
 let v=march(l,r.x,r.y,22,jitter,world_size(2.));
 return vec4f(v[0],v[1].g);
}
/// Four soft looks: they take away the pattern of the shifted steps and leave no squares.
fn cloud(uv:vec2f)->vec4f{
 let d=0.5/vec2f(textureDimensions(haze));
 return 0.25*(textureSampleLevel(haze,filt,uv+d,0.)+textureSampleLevel(haze,filt,uv-d,0.)
  +textureSampleLevel(haze,filt,uv+vec2f(d.x,-d.y),0.)+textureSampleLevel(haze,filt,uv+vec2f(-d.x,d.y),0.));
}
fn film(c:vec3f)->vec3f{
 let v=max(c,vec3f(0.));
 let soft=1.-exp(-v*1.15);
 return pow(soft,vec3f(0.80));
}
fn grain(p:vec2f)->vec3f{
 let a=fract(52.9829189*fract(dot(p,vec2f(0.06711056,0.00583715))));
 let b=fract(52.9829189*fract(dot(p+37.7,vec2f(0.00583715,0.06711056))));
 return vec3f(a-0.5,b-0.5,0.5-a)/255.;
}
/// The deep sky behind: it hardly moves.
fn beyond(p:vec2f)->vec3f{
 let e=g.eye.xy;
 let a=(p+e*0.030)/900.;
 let n=textureSampleLevel(puffs,wrap,vec3f(a,0.31),0.);
 let m=textureSampleLevel(puffs,wrap,vec3f(a*2.7,0.77)+n.xyz*0.10,0.);
 let cloud_=smoothstep(0.42,0.95,n.r*0.72+m.r*0.42);
 var c=vec3f(0.0035,0.0065,0.020)+vec3f(0.020,0.022,0.085)*cloud_+vec3f(0.045,0.008,0.050)*smoothstep(0.52,0.98,n.g*0.66+m.g*0.40);
 c*=0.8+0.4*m.b;
 return c+stars(p+e*0.047,9.,0.34)*0.36+stars(p+e*0.075,34.,0.48)*0.62+stars(p+e*0.10,127.,0.85)*0.9;
}
/// Rings and lines of the floor; finer with the distance.
fn chart_lines(l:Look)->f32{
 let z=l.cam.z/max(-l.way.z,0.0004);
 let at=(l.cam+l.way*z).xy;
 let r=length(at)/RIM*0.495;
 let arm=abs(fract(r*12.+0.5)-0.5)/max(fwidth(r*12.),0.00001);
 let sector=abs(fract(atan2(at.y,at.x+0.001)*2.54648+0.5)-0.5);
 let spokes=sector/max(0.00001,fwidth(sector));
 let fine=clamp(z/900.,0.75,2.6);
 let px=1./max(unit()*0.75,1.);
 let ink=0.74*exp(-arm*px*0.66*fine)+0.33*exp(-spokes*px*0.73*fine)*smoothstep(0.012,0.075,r);
 return ink*clamp(1.35-z/2900.,0.30,1.)*(1.-smoothstep(0.40,0.495,r))*smoothstep(150.,420.,z);
}
@fragment fn space(@builtin(position) pos:vec4f)->@location(0) vec4f{
 let p=pixel(pos.xy);
 let t=g.clock.x;
 let l=look(p);
 let v=cloud(pos.xy/g.wh.xy);
 var c=film(beyond(p)*v.a*1.2+v.rgb);
 let ink=chart_lines(l);
 c=mix(c,vec3f(0.10,0.80,0.98),ink*(0.50+0.42*v.a));
 c+=trail(p,t*0.138+0.055,false)+trail(p,t*0.051+0.24,true)+trail(p+vec2f(62.,-21.),t*0.051+0.24,true);
 c*=1.-0.45*smoothstep(421.,810.,length(p-vec2f(640.,350.)));
 return color(c+grain(pos.xy),g.clock.y);
}
struct Sun { @builtin(position) pos:vec4f, @location(0) v:vec2f, @location(1) @interpolate(flat) tint:vec4f, @location(2) @interpolate(flat) shape:vec2f }
/// One star: a point that keeps its light when it is smaller than a picture point. The second pass draws those before the chosen place.
fn sun(i:u32,at:vec4f,tint:vec4f,front:bool)->Sun{
 var o=Sun(vec4f(2.,2.,2.,1.),vec2f(0.),vec4f(0.),vec2f(1.,0.));
 let w=vec3f(rotate(at.xy,-turn()),at.z);
 let e=g.eye;
 let z=1030.-e.y-w.y;
 let cut=g.wh.z;
 if z<70. || front!=(z<cut){return o;}
 let f=930.*e.z/z;
 let p=vec2f(640.+(w.x-e.x)*f,177.+e.w-e.y*0.17+(EYE_H-w.z)*f);
 let half_=g.wh.xy/unit()*0.5;
 if any(abs(p-vec2f(640.,360.))>half_+12.){return o;}
 // Dust above it.
 let l=look(p);
 var dark=1.;
 let span=inside(l);
 if span.x<min(z,span.y){dark=march(l,span.x,min(z,span.y),5,0.5,world_size(4.))[1].g;}
 let big=tint.a>0.5;
 let bright=fract(tint.a*2.);
 var size=at.w*f*unit();                     // radius in picture points
 let least=select(0.62,1.1,big)*max(1.,unit()*0.42);
 var light=(0.20+1.05*bright)*min(1.,pow(size/least,1.25));
 size=clamp(size,least,select(1.45,2.8,big)*unit());
 light*=0.86+0.14*sin(g.clock.x*(1.1+bright*2.)+at.x*3.1+at.y);
 light*=dark*smoothstep(70.,190.,z);
 if light<0.012{return o;}
 let reach=select(2.6,9.,big);
 let side=array<vec2f,6>(vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(-1.,1.),vec2f(-1.,1.),vec2f(1.,-1.),vec2f(1.,1.))[i];
 let xy=((p-vec2f(640.,360.))*unit()+side*size*reach)*2./g.wh.xy;
 o.pos=vec4f(xy.x,-xy.y,0.,1.);
 o.v=side*reach;
 o.tint=vec4f(tint.rgb,light);
 o.shape=vec2f(select(0.,1.,big),bright);
 return o;
}
@vertex fn far_sun(@builtin(vertex_index) i:u32,@location(0) at:vec4f,@location(1) tint:vec4f)->Sun{return sun(i,at,tint,false);}
@vertex fn near_sun(@builtin(vertex_index) i:u32,@location(0) at:vec4f,@location(1) tint:vec4f)->Sun{return sun(i,at,tint,true);}
@fragment fn shine(s:Sun)->@location(0) vec4f{
 let d=dot(s.v,s.v);
 var a=exp(-d*1.5);
 var c=mix(s.tint.rgb,vec3f(1.),0.55*a);
 if s.shape.x>0.5{
    let q=abs(s.v);
    let edge=saturate(1.-max(q.x,q.y)/9.);
    let ray=exp(-q.y*2.6)*exp(-q.x*0.42)+exp(-q.x*2.6)*exp(-q.y*0.42);
    a=a+(0.30*ray+0.20*exp(-sqrt(d)*0.75))*edge*edge;
 }
 let v=c*a*s.tint.a*g.clock.y;
 return vec4f(color(v,1.).rgb,0.);
}
/// A destination with the dust that lies before it.
@fragment fn shade_deep(input:Tile)->@location(0) vec4f{
 let v=disc(input);
 let b=g.bodies[input.index];
 let l=look(pixel(input.pos.xy));
 let r=inside(l);
 let end=min(r.y,b.pos.w);
 var c=v.rgb;
 if r.x<end && v.a>0.01{
    let m=march(l,r.x,end,16,0.25+0.5*fract(52.9829189*fract(dot(input.pos.xy,vec2f(0.06711056,0.00583715)))),world_size(2.));
    let much=select(0.85,0.55,b.flags.x>0.);
    c=c*mix(vec3f(1.),m[1],much)+film(m[0])*much*0.8;
 }
 return color(c+grain(input.pos.xy),v.a*g.clock.y);
}
