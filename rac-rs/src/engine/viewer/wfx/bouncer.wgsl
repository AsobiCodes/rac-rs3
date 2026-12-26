// c.g.x selects the shell, a span of its path, or split soot.
fn bouncer_vertex(c: Card, vi: u32) -> VOut {
    var o: VOut;
    let q = corner(vi);
    let r = c.m.z/6.;
    var p = c.p0.xyz + (wu.right.xyz*q.x + wu.up.xyz*q.y)*(0.5*c.m.z);
    var uv = q;
    if c.g.x == 0. {
        p += unit_or(wu.eye.xyz-c.p0.xyz,wu.up.xyz)*(1.04*r);
    } else if c.g.x == 1. {
        let last = q.x > 0.;
        let edge = select(c.f,c.c1,last);
        p = select(c.p0.xyz,c.b.xyz,last) + edge.xyz*(q.y*0.5*c.m.z*(0.24+0.76*edge.w));
        uv = vec2f(edge.w,q.y);
    } else {
        p.z += c.m.z*(0.28+0.12*c.f.w);
    }
    o.pos = world_clip(u.view_proj,p);
    o.wp = vec4f(p,1.);
    o.uv = uv; o.cell = vec4f(0.,0.,1.,0.);
    o.k = vec4f(1.,c.g.z,18.,0.); o.col = c.c0;
    o.mk = vec4f(c.g.x,c.f.w,0.,0.); o.fb = vec4f(0.);
    return o;
}
fn bouncer_air(i: VOut, gx: vec2f, gy: vec2f) -> FxOut {
    let q = i.uv;
    var rgb = vec3f(0.);
    var op = 0.;
    let dye = i.col.rgb*i.col.rgb;
    if i.mk.x == 0. {
        let p = q*3.;
        let r = length(p);
        if r >= 3. {discard;}
        let h = p*(2.15+0.52*r*r);
        let grid = vec2f(1.73205,1.);
        let a = abs(h-grid*round(h/grid));
        let b = abs(h-grid*(floor(h/grid)+0.5));
        let d = min(max(dot(a,vec2f(0.866025,0.5)),a.y),max(dot(b,vec2f(0.866025,0.5)),b.y));
        let aa = max(length(gx),length(gy))*3.;
        let wire = smoothstep(0.38,0.49,d)*(1.-smoothstep(0.06,0.32,aa));
        let bevel = clamp(0.52+0.41*p.y-0.18*p.x,0.,1.);
        let skin = (0.025+0.48*wire*bevel)*(1.-smoothstep(0.84,1.,r));
        let rim = exp2(-34.*(r-1.)*(r-1.))*(0.13+0.27*bevel+0.13*wire+i.mk.y*0.25);
        let halo = smoothstep(0.76,1.14,r)*exp2(-2.2*(r-1.)*(r-1.));
        rgb = dye*(skin+rim+halo*(0.19+0.35*i.mk.y));
    } else if i.mk.x == 1. {
        rgb = dye*(0.44*exp2(-26.*q.y*q.y)+0.12*exp2(-5.*q.y*q.y))*q.x;
    } else {
        let t = i.mk.y;
        let f = t*63.;
        let st = clamp(q*vec2f(0.5,-0.5)+0.5,vec2f(0.008),vec2f(0.992));
        let s = vec2f(floor(f)%8.,floor(f/8.));
        let e = min(63.,floor(f)+1.);
        let a = textureSampleGrad(book,asamp,(s+st)/8.,1,gx/16.,gy/16.).rg;
        let b = textureSampleGrad(book,asamp,(vec2f(e%8.,floor(e/8.))+st)/8.,1,gx/16.,gy/16.).rg;
        let soot = mix(a,b,fract(f));
        let edge = smoothstep(0.32,0.72,length(q+vec2f(0.,0.37)))*smoothstep(-0.45,0.02,q.y);
        let roll = smoothstep(0.18,0.68,soot.r);
        let fade = 1.-smoothstep(0.76,1.,t);
        op = (0.70-0.31*roll)*edge*soot.g*fade;
        rgb = dye*(0.022+0.18*roll)*op;
    }
    rgb *= i.col.a;
    return FxOut(vec4f(rgb,op),vec4f(rgb*i.k.y*wu.t.z*soft.p.w,0.));
}
