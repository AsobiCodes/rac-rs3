struct Body { pos:vec4f, sea:vec4f, land:vec4f, air:vec4f, flags:vec4f }
struct View { wh:vec4f, eye:vec4f, clock:vec4f, bodies:array<Body,30> }
@group(0) @binding(0) var<uniform> g:View;
@group(0) @binding(1) var dust:texture_2d<f32>;
@group(0) @binding(2) var filt:sampler;
@group(0) @binding(3) var sheet:texture_2d<f32>;
const ice=vec3f(0.27,0.87,1.);
const gold=vec3f(1.,0.74,0.25);
fn unit()->f32{return min(g.wh.x/1280.,g.wh.y/720.);}
fn pixel(p:vec2f)->vec2f{return (p-g.wh.xy*0.5)/unit()+vec2f(640.,360.);}
fn rotate(p:vec2f,a:f32)->vec2f{let c=cos(a);let s=sin(a);return vec2f(c*p.x-s*p.y,s*p.x+c*p.y);}
fn color(c:vec3f,a:f32)->vec4f{
 let v=max(c,vec3f(0.));
 return vec4f(select(v,pow((v+0.055)/1.055,vec3f(2.4)),g.wh.w>0.5),saturate(a));
}
fn hash(p:vec2f)->f32{
 var v=fract(p.xyx*vec3f(0.1031,0.1030,0.0973));
 v+=dot(v,v.yzx+33.33);
 return fract((v.x+v.y)*v.z);
}
fn noise(p:vec2f)->f32{
 let i=floor(p);let a=fract(p);let u=a*a*(3.-2.*a);
 return mix(mix(hash(i),hash(i+vec2f(1.,0.)),u.x),mix(hash(i+vec2f(0.,1.)),hash(i+1.),u.x),u.y);
}
fn stars(p:vec2f,w:f32,size:f32)->vec3f{
 let id=floor(p/w);
 let r=hash(id);
 let q=(fract(p/w)-0.13-vec2f(hash(id+0.51),hash(id-1.11))*0.74)*w;
 let k=dot(q,q)/(size*size);
 let light=(0.63+0.36*sin(1.7*g.clock.x+r*381.))*r*r;
 let halo=exp(-0.066*k)*0.14+exp(-k*1.35);
 return mix(vec3f(0.49,0.76,1.),vec3f(1.,0.83,0.58),hash(id+0.07))*light*halo*2.;
}
fn trail(p:vec2f,t:f32,ship:bool)->vec3f{
 let u=fract(t)*2.1;
 let head=vec2f(-220.+u*1760.,select(72.+u*296.,462.-u*254.,ship));
 let a=rotate(p-head,select(-0.166,0.143,ship));
 let dist=length(a);
 var c=ice*(exp(-dist*0.32)*1.5+exp(-abs(a.y)*1.17)*exp(min(0.,a.x*0.015))*step(a.x,0.));
 if ship {
    let wing=abs(a.y)-max(0.,(5.-a.x)*0.47);
    c*=0.68;
    if wing<0. && a.x> -6.{c=mix(vec3f(0.06,0.13,0.2),vec3f(0.77,0.9,1.),smoothstep(-2.,0.,wing));}
    if abs(a.x+6.)<1.6 && abs(abs(a.y)-3.)<1.2{c=gold;}
 }else{c+=vec3f(1.)*exp(-dist*0.69);}
 return c;
}
@vertex fn quad(@builtin(vertex_index) i:u32)->@builtin(position) vec4f{
 return vec4f(array<vec2f,3>(vec2f(-1.,-1.),vec2f(3.,-1.),vec2f(-1.,3.))[i],0.,1.);
}
// Inverse perspective of a horizontal world plane. Different heights, shear and
// angular speeds keep the two dust strata in motion across the entire field.
fn galactic(p:vec2f,t:f32)->vec3f{
 let eye=g.eye;
 let horizon=177.+eye.w-eye.y*0.17;
 let d=max(1.,p.y-horizon);
 let z=253.*1030.*eye.z/d;
 let world=vec2f((p.x-640.)*z/(930.*eye.z)+eye.x,1030.-eye.y-z);
 let v=rotate(world*0.000357,t*0.021);
 let r=length(v);
 let layer=textureSampleLevel(dust,filt,v+vec2f(0.498,0.493),0.).rgb;
 let w=rotate((world+vec2f(0.,18.))*0.000442,-t*0.012+0.24);
 let haze=textureSampleLevel(dust,filt,w+0.5,0.).bgr;
 let grain=noise(world*0.097)*0.42+noise(world*0.23)*0.29+noise(world*0.51)*0.22+hash(floor(world*0.86))*0.07;
 let clouds=(layer*layer*vec3f(0.78,0.72,0.96)+haze*vec3f(0.095,0.165,0.22))*(0.18+0.93*grain);
 let arm=abs(fract(r*12.+0.5)-0.5)/max(fwidth(r*12.),0.00001);
 let sector=abs(fract(atan2(world.y,world.x+0.001)*2.54648+0.5)-0.5);
 let spokes=sector/max(0.00001,fwidth(sector));
 let ink=0.74*exp(-arm*0.66)+0.33*exp(-spokes*0.73);
 return (mix(clouds,vec3f(0.10,0.86,1.),ink))*(1.-smoothstep(0.40,0.495,r))*smoothstep(36.,115.,d);
}
fn core()->vec2f{return vec2f(640.-g.eye.x*930.*g.eye.z/(1030.-g.eye.y),177.+g.eye.w-g.eye.y*0.17+253.*1030.*g.eye.z/(1030.-g.eye.y));}
@fragment fn field(@builtin(position) pos:vec4f)->@location(0) vec4f{
 let p=pixel(pos.xy);
 let t=g.clock.x;
 let a=p+g.eye.xy*0.047;
 let b=p+g.eye.xy*0.19;
 let neb=noise(a*0.004+0.005*t)*noise(a*0.012);
 var c=vec3f(0.005,0.012,0.044)+vec3f(0.053,0.098,0.24)*neb;
 c+=stars(a,9.,0.52)*0.45+stars(b,26.,0.86)*0.76+stars(p+g.eye.xy*0.33,67.,1.36)*0.92;
 c+=galactic(p,t);
 let v=(p-core())/g.eye.z;
 let hot=exp(-length(v*vec2f(0.011,0.038)));
 c+=vec3f(1.,0.66,0.32)*(0.90*hot+0.19*exp(-length(v)*0.011))*(1.+0.078*sin(2.1*t));
 c+=vec3f(1.,0.97,0.79)*(0.66*exp(-abs(v.y)*0.33-abs(v.x)*0.008)+0.9*hot*hot);
 c=c/(1.+max(c-vec3f(0.72),vec3f(0.))*0.65);
 c+=trail(p,t*0.138+0.055,false)+trail(p,t*0.051+0.24,true)+trail(p+vec2f(62.,-21.),t*0.051+0.24,true);
 c*=1.-0.45*smoothstep(421.,810.,length(p-vec2f(640.,350.)));
 return color(c,g.clock.y);
}
@fragment fn hud(@builtin(position) pos:vec4f)->@location(0) vec4f{
 let ink=textureLoad(sheet,vec2i(pos.xy),0);
 let rgb=ink.rgb/max(ink.a,0.00001);
 let v=min(pos.xy,g.wh.xy-pos.xy)/unit();
 let edge=min(min(v.x,v.y),0.707107*(v.x+v.y-38.));
 let rail=exp(-abs(edge-7.)*0.68);
 let notch=step(v.y,min(21.,117.-abs(pos.x-g.wh.x*0.5)/unit()));
 let metal=vec3f(0.35,0.53,0.67)*(0.53+0.41*cos(v.y*0.46))+ice*0.71*exp(-abs(v.y-17.)*1.4);
 let steel=mix(rgb,vec3f(0.19,0.36,0.49)+ice*0.93*rail,1.-smoothstep(10.,23.,edge));
 return vec4f(mix(steel,metal,notch),max(ink.a,max(rail,notch)));
}