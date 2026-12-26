// Dispersive, world-space swells. Two crossing groups modulate the local
// frequency, direction and amplitude. Use the same height and its derivative
// on the displaced grid and on the reflective surface.
struct OceanRoll {height:f32, slope:vec2f, breaker:f32, wind:f32, fronts:vec2f, rip:vec2f}
fn oceanRoll(x:vec2f,t:f32,power:f32)->OceanRoll {
    if(power<=0.){return OceanRoll(0.,vec2f(0.),0.,.5,vec2f(2.),vec2f(0.));}
    let ax=vec2f(.0327,-.0539);
    let ay=vec2f(.0684,.0281);
    let az=vec2f(-.0441,.0867);
    let g=vec3f(dot(x,ax),dot(x,ay),dot(x,az))-t*vec3f(.275,.433,.237)+vec3f(.78,.28,4.52);
    let v=sin(g);
    let dv=cos(g);
    let wind=.5+dot(v,vec3f(.239,.148,-.113));
    let grad=ax*(.239*dv.x)+ay*(.148*dv.y)-az*(.113*dv.z);
    let flow=vec4f(.74,-.51,1.42,.97);
    let shear=vec4f(-.46,1.31,-.23,-1.7);
    let crosswind=vec4f(.38,.57,-.88,1.12);
    let kx=vec4f(.163,.237,-.326,.483);
    let ky=vec4f(.093,-.116,.285,.315);
    let phase=x.x*kx+x.y*ky-t*vec4f(1.02,1.29,1.53,1.79)+vec4f(.2,1.84,3.54,.87)
            +flow*v.x+shear*v.y+crosswind*v.z;
    let a=sin(phase);
    let amp=power*vec4f(.322,.247,.131,.094);
    let h=dot(amp,a+.23*(a*a-.5));
    let advancing=cos(phase);
    let dh=amp*advancing*(1.+.46*a);
    let ds=vec2f(dot(dh,kx),dot(dh,ky))
             +ax*(dv.x*dot(dh,flow))+ay*(dv.y*dot(dh,shear))+az*(dv.z*dot(dh,crosswind));
    let scale=.691+.554*wind;
    let m=dot(a,vec4f(.37,.32,.196,.134));
    // Use the crest plane independently of the shorter interference waves.
    // Hide the trough crossing and bend the lip around small waves.
    let warp=vec2f(.129,-.143)*a.z+vec2f(-.093,.138)*a.w;
    let front=select(vec2f(2.),advancing.xy+warp+vec2f(.037,.045),a.xy>vec2f(0.));
    return OceanRoll(h*scale,ds*scale+grad*(.554*h),smoothstep(.59,.995,m+.16*(wind-.5)),wind,front,.5+.5*a.zw);
}
// A smooth random lattice gives wind-streaks, with no second texture pool or
// lookup depending on screen coordinates. Hash the four neighbours at once.
fn seaGrain(x:vec2f)->f32 {
    let a=floor(x);
    let f=fract(x);
    let t=f*f*(3.-2.*f);
    var h=vec4u(vec4i(vec4f(a.x)+vec4f(0.,1.,0.,1.)))*1597334677u
         +vec4u(vec4i(vec4f(a.y)+vec4f(0.,0.,1.,1.)))*3812015801u;
    h=(h^(h>>vec4u(16u)))*2246822519u;
    h=(h^(h>>vec4u(13u)))*3266489917u;
    let v=vec4f(h>>vec4u(8u))*(1./16777216.);
    let line=mix(v.xy,v.zw,vec2f(t.y));
    return mix(line.x,line.y,t.x);
}
fn seaGust(p:vec2f,t:f32)->vec2f {
    let q=vec2f(.673*p.x+.74*p.y,-.74*p.x+.673*p.y);
    let trail=seaGrain(q*vec2f(.112,.044)-t*vec2f(.142,.032));
    let wake=seaGrain(q.yx*vec2f(.186,.346)+vec2f(trail*1.17-.23*t,trail-.357*t));
    return vec2f(trail,wake);
}
fn seaLace(p:vec2f,t:f32,gust:vec2f,foot:f32)->f32 {
    let drift=p+vec2f(-.26*t+.13*gust.y,.183*t+.21*gust.x);
    let a=seaGrain(drift*2.19);
    let b=seaGrain(vec2f(drift.x*.7+drift.y,drift.y*.7-drift.x)*4.37+a*.71);
    let ridges=1.-smoothstep(.026,.277,abs(a+.293*b-.588));
    return mix(.61*ridges+.39*b,.46,smoothstep(.04,.31,foot));
}

// Sub-pixel gravity ripples fade at grazing angles. Two roughness scales
// with independent drift give narrow glints across the backs of broad waves.
fn oceanCapillary(x:vec2f,t:f32,foot:f32,bend:f32)->vec3f {
    let v=vec4f(1.)-smoothstep(vec4f(.27,.17,.086,.036),vec4f(1.05,.71,.30,.13),vec4f(foot));
    let q=vec2f(dot(x,vec2f(.83,.558)),dot(x,vec2f(-.558,.83)));
    let j=sin(q.y*.56-t*.43)+.57*sin(q.x*.74+q.y*.38+t*.54)+bend;
    let a=sin(q.x*vec4f(1.48,-.73,3.54,8.33)+q.y*vec4f(.38,2.47,2.74,-4.31)
              -t*vec4f(2.42,3.13,4.65,5.69)+j*vec4f(.89,1.53,-2.16,3.46));
    let b=v*a;
    return vec3f(dot(b,vec4f(.048,-.022,.026,.015)),dot(b,vec4f(.027,.047,.012,-.019)),
                 .5+dot(b,vec4f(.143,.121,-.128,.104)));
}

// Travel along either dominant wave. Both fronts can break independently.
// Requiring every phase to peak in one place turns the sea into bright dots.
fn crestWake(front:vec2f,gust:vec2f,rip:vec2f,foot:f32)->f32{
    // Wind tears the forward lip. Filter the edge over the distance
    // covered by one pixel and leave a softer patch on its lee side.
    // Break only the steep part pushed ahead by the wind. A second
    // swell begins to spill when the first is losing energy.
    let fan=vec2f(.67*gust.x+.33*gust.y,.68*(1.-gust.x)+.32*gust.y);
    let wet=smoothstep(vec2f(.475,.499),vec2f(.752,.77),.65*fan+.35*rip);
    let drift=vec2f(.44,-.38)*(gust.y-.5)+vec2f(.21,.163)*(gust.x-.5)
        +vec2f(-.19,.24)*(rip.yx-.5);
    let q=front+drift;
    let width=vec2f(.16,.23)*min(1.7,foot);
    let ribbon=vec2f(1.)-smoothstep(vec2f(.012),vec2f(.147,.164)+width,abs(q));
    let leeward=smoothstep(vec2f(-.03),vec2f(.11),q)*
        (vec2f(1.)-smoothstep(vec2f(.107,.124),vec2f(.4,.462)+width,q));
    let core=ribbon*vec2f(.106,.13)/(vec2f(.106,.13)+width)+.38*leeward;
    let white=core*wet*vec2f(.82,.67);
    return max(white.x,white.y);
}
