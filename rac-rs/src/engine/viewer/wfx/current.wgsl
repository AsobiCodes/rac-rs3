// Smooth random knots in distance and time. Four independent lanes
// travel down the same world span, sharing only its ends and its large bend.
fn current_hash(x:vec4f)->vec4f {
    var p=fract(x*0.1031);
    p=p*(p+vec4f(33.33));
    return fract(p*(p+p));
}
fn current_noise(x:vec4f)->vec4f {
    let a=floor(x);
    let b=fract(x);
    return mix(current_hash(a),current_hash(a+vec4f(1.0)),b*b*(3.0-2.0*b))*2.0-1.0;
}
fn current_bundle(i:VOut, pixel:f32)->FxOut {
    let u=clamp(i.uv.x,0.0,1.0);
    let y=i.uv.y*2.0-1.0;
    let seed=i.fb.x;
    let t=wu.t.x;
    let p=seed+u*5.7;
    let swing=4.0*u*(1.0-u);
    let drift=sin(4.3*u+t*11.4+seed)*0.28;
    let phase=vec4f(p+t*4.1,p*2.71-t*6.3,p*7.11+t*16.1,p*17.53-t*21.2);
    let bend=dot(current_noise(phase),vec4f(0.25,0.12,0.05,0.027));
    let lane=vec4f(0.0,5.13,18.3,36.72)+vec4f(seed);
    let warp=current_noise(vec4f(phase.y)+lane)*0.24+current_noise(vec4f(phase.z)+lane)*0.098+current_noise(vec4f(phase.w)+lane)*0.045;
    let c=(drift+bend)*swing;
    let strands=vec4f(c)+warp*(0.14+0.86*swing);
    let d=abs(vec4f(y)-strands);
    let aa=clamp(pixel,0.006,0.28);
    let width=vec4f(0.023,0.015,0.011,0.008);
    let k=d/(width+vec4f(aa));
    let heat=exp2(-k*k)*width/(width+vec4f(aa));
    let filament=dot(heat,vec4f(2.1,1.45,1.35,1.17));
    let veil=dot(exp2(-d*d*41.0),vec4f(0.065));
    let fringe=dot(exp2(-abs(d-vec4f(0.067,0.115,0.021,0.038))*96.0),vec4f(0.32));
    let along=(1.0-0.65*u*u)*(1.0-smoothstep(0.93,1.0,abs(y)));
    let alpha=i.col.a*along*soft_fade(i.pos,0.08);
    let core=select(vec3f(0.83,0.94,1.0),vec3f(1.0,0.12,0.033),i.col.r>i.col.b);
    let ice=mix(i.col.rgb,core,smoothstep(0.7,2.4,filament)*0.83);
    let rgb=(ice*filament*1.52+i.col.rgb*(fringe+veil+0.03*exp2(-y*y*6.0)))*alpha;
    return FxOut(vec4f(rgb,0.0),vec4f(rgb*0.63*wu.t.z*soft.p.w,0.0));
}

// Volumetric coordinates stay attached across a crease between floor and wall.
fn current_ground(i:VOut,d:vec3f,sx:vec3f,sy:vec3f)->FxOut {
    let r=length(d)/i.mk.w;
    let age=i.fb.x;
    if r>=1.0 {discard;}
    let v=d/(0.14+length(d));
    let t=wu.t.x;
    let s=i.fb.y*33.1;
    let x=vec4f(v.x+v.z*0.62,v.y-v.z*0.82,v.x+v.y,v.x-v.y+v.z);
    let y=vec4f(v.y+v.z,v.x+v.z,v.y-v.x+v.z,v.z);
    let a=current_noise(y*5.0+vec4f(s+r*7.4+t*2.9));
    let b=current_noise(y*21.0+vec4f(s+r*25.8-t*8.6));
    let q=x+0.22*a+0.065*b+0.032*current_noise(61.0*y+vec4f(72.0*r+t*13.0));
    let aa=clamp((length(sx)+length(sy))*0.46/(0.15+length(d)),0.003,0.06);
    let f=abs(q)/(aa+0.013);
    let line=dot(exp2(-f*f),vec4f(1.0))*0.016/(aa+0.007);
    let glow=dot(exp2(-145.0*q*q),vec4f(0.13));
    let gate=1.0-smoothstep(0.72,1.0,r);
    let wave=1.0-smoothstep(age*5.2,age*5.2+0.16,r);
    let rgb=(i.col.rgb*(glow+line*1.7)+vec3f(line*line*0.32))*gate*wave*i.col.a*(1.0-age);
    return FxOut(vec4f(rgb,0.0),vec4f(rgb*0.59*wu.t.z*soft.p.w,0.0));
}
