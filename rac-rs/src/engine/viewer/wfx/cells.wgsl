// A field is one depth-tested analytical surface, never a set of tiny
// disconnected streaks. Units in the face plane are fractions of its radius.
fn wfx_cell(q: vec2f) -> vec3f {
    let pitch=vec2f(1.0,1.7320508);
    let centre0=round(q/pitch)*pitch;
    let centre1=(round(q/pitch-vec2f(0.5))+vec2f(0.5))*pitch;
    let centre=select(centre0,centre1,distance(q,centre1)<distance(q,centre0));
    let g=abs(q-centre);
    return vec3f(centre,0.5-max(g.x,dot(g,vec2f(0.5,0.8660254))));
}

fn wfx_field(i: VOut, footprint: f32) -> FxOut {
    let uv=vec2f(i.uv.x-0.5,0.5-i.uv.y)*2.0;
    let rho=length(uv);
    if rho>1.0 {discard;}
    let xy=uv*vec2f(1.0,i.mk.y);
    let shell=i.k.z==8.0;
    let height=sqrt(max(0.0,1.0-rho*rho));
    let warp=select(1.0,1.36/(0.44+height),shell);
    let freq=abs(i.mk.x);
    let cell=wfx_cell(xy*warp*freq);
    let centre=cell.xy/(freq*warp);
    let aa=clamp(footprint*freq*warp*0.52,0.005,0.085);
    let sharp=1.0-smoothstep(0.008,0.025+aa,cell.z);
    let haze=exp2(-cell.z*cell.z*81.0);
    let lip=exp2(-850.0*(cell.z-0.058)*(cell.z-0.058));
    let tm=wu.t.x;
    let seed=fract(sin(dot(cell.xy,vec2f(34.127,78.173)))*4391.27);
    let wave=pow(max(0.0,0.5+0.5*cos(9.0*length(centre)-3.4*tm+seed*1.35)),5.0);
    var origin=i.fb.xy;
    if shell {origin=vec2f(dot(i.fb.xyz,wu.right.xyz),dot(i.fb.xyz,wu.up.xyz));}
    let hitAge=(tm-i.fb.w)/max(0.05,i.mk.z);
    let cd=length(centre-origin);
    let ring=exp2(-118.0*(length(xy-origin)-2.4*hitAge)*(length(xy-origin)-2.4*hitAge));
    let stepDist=cd-2.4*hitAge;
    let front=exp2(-65.0*stepDist*stepDist);
    let hot=(1.0-smoothstep(0.14,0.35,cd))*(1.0-smoothstep(0.12,0.59,hitAge));
    let flare=max(hot,front*(0.62+0.38*seed))*(1.0-smoothstep(0.3,1.0,hitAge));
    let edgeGlow=select(vec3f(0.46,0.28,1.0),vec3f(0.09,0.90,1.0),shell);
    let hitHue=select(vec3f(1.0,0.20,0.94),vec3f(0.18,0.8,1.0),shell);
    let envelope=(1.0-smoothstep(0.966,0.999,rho))*soft_fade(i.pos,0.035)*i.col.a;
    let impact=(hitHue*flare*(0.95+sharp)+vec3f(0.61,0.81,1.0)*ring*0.42)*(1.0-smoothstep(0.52,1.0,hitAge));
    if i.mk.x<0.0 {
        let echo=impact*envelope;
        return FxOut(vec4f(echo,0.0),vec4f(echo*0.54*wu.t.z*soft.p.w,0.0));
    }
    let rim=exp2(-1650.0*(rho-0.95)*(rho-0.95));
    let outer=exp2(-31000.0*(rho-0.967)*(rho-0.967));
    let inner=exp2(-36000.0*(rho-0.916)*(rho-0.916));
    let boundary=select(vec3f(1.0,0.14,0.97),vec3f(0.12,0.92,1.0),shell);
    let frame=boundary*(0.34*rim+1.55*outer+select(1.14,0.12,shell)*inner);
    let transparency=select(1.0,0.10+0.90*smoothstep(0.46,0.94,rho),shell);
    let edge=sharp*(0.74+0.22*wave)+0.18*haze+0.085*lip;
    let fill=i.col.rgb*(0.05+0.13*wave+0.058*seed+0.06*rho);
    let rgb=(frame*i.mk.w+(edgeGlow*edge*i.mk.w+fill)*transparency+impact)*envelope;
    let alpha=min(0.78,(0.13+0.38*haze+0.115*wave+0.14*seed)*transparency+0.21*rim+0.41*flare)*envelope;
    return FxOut(vec4f(rgb*0.81,alpha),vec4f(rgb*0.59*wu.t.z*soft.p.w,0.0));
}

fn wfx_flake(i: VOut) -> FxOut {
    let a=i.fb.x*6.2831853+(i.fb.x-0.5)*i.fb.y*21.0;
    let q=i.uv*2.0-vec2f(1.0);
    let sc=vec2f(sin(a),cos(a));
    let local=abs(vec2f(dot(sc,q),dot(vec2f(sc.y,-sc.x),q)));
    let xy=local*vec2f(1.0,1.0/max(0.13,abs(cos(i.fb.y*8.0+a))));
    let d=max(xy.x,dot(xy,vec2f(0.5,0.8660254)));
    let line=exp2(-320.0*(d-0.69)*(d-0.69));
    let fade=(1.0-smoothstep(0.73,0.82,d))*i.col.a*soft_fade(i.pos,0.04);
    let rgb=i.col.rgb*(0.16+1.67*line)*fade;
    return FxOut(vec4f(rgb,0.35*fade),vec4f(rgb*0.49*wu.t.z*soft.p.w,0.0));
}

// The projected cells follow a broad ellipse underneath a wall. The globe
// has a narrower annular highlight where its lower limb meets the ground.
fn wfx_foot(i:VOut,d:vec3f,sx:vec3f,sy:vec3f)->FxOut{
    let axis=i.fb.xy;
    let panel=i.fb.z==3.0;
    let n=cross(sx,sy);
    let vz=abs(n.z)/max(length(n),0.0000001);
    let height=1.0-smoothstep(0.23,0.54,abs(d.z));
    let plane=vec2f(dot(d.xy,axis),dot(d.xy,vec2f(-axis.y,axis.x)));
    let q=select(d.xy,plane*vec2f(1.0,2.24),panel);
    let r=length(q)/i.mk.w;
    if r>=1.0 || vz<0.7 || height<=0.0 {discard;}
    let edge=1.0-smoothstep(0.40,0.99,r);
    let cell=wfx_cell(q/max(0.08,i.fb.w));
    let line=exp2(-100.0*cell.z*cell.z);
    let limb=exp2(-920.0*(r-0.58)*(r-0.58));
    let pool=select(0.20*edge+0.65*limb,edge*(0.14+0.39*line),panel);
    let rgb=i.col.rgb*(pool*height*i.col.a*smoothstep(0.70,0.96,vz));
    return FxOut(vec4f(rgb,0.0),vec4f(rgb*0.44*wu.t.z*soft.p.w,0.0));
}
