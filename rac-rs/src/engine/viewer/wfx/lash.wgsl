// Scene-space plasma. All masks are straight RGBA8 UNORM, dyed per level.
// Bindings 5 and 6 are native-size arrays. Only the strips wrap horizontally.
@group(1) @binding(5) var lash_strips: texture_2d_array<f32>;
@group(1) @binding(6) var lash_forks: texture_2d_array<f32>;
@group(1) @binding(7) var lash_burst: texture_2d<f32>;
@group(1) @binding(8) var lash_grip: texture_2d<f32>;
@group(1) @binding(9) var lash_spark0: texture_2d<f32>;
@group(1) @binding(10) var lash_spark1: texture_2d<f32>;
@group(1) @binding(11) var lash_repeat: sampler;

struct LashVertex {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(linear) screen: vec4f,
    @location(1) along: f32,
    @location(2) @interpolate(flat) style: vec4f,
    @location(3) @interpolate(flat) dye: vec2f,
}

@vertex fn vs_lash(@builtin(vertex_index) vi:u32, @builtin(instance_index) ii:u32) -> LashVertex {
    let c=cards[ii];
    let q=corner(vi);
    let st=q*0.5+0.5;
    let mode=c.v0.x;
    var o:LashVertex;
    var base=c.p0.xyz;
    var shift=c.c0.xy+st.x*c.c0.zw+st.y*c.c1.xy;
    o.screen=vec4f(st,0.,0.);
    o.along=0.;
    if mode<2. {
        let last=q.x>0.;
        let edge=select(c.c0,c.c1,last);
        let side=select(q.y,st.y,mode==1.);
        base=select(base,c.b.xyz,last);
        shift=edge.xy*side;
        o.along=select(-c.g.x-1.,c.f.w,last);
        // Perspective U for the blade. Sheet travel and the signed transverse
        // distance interpolate in screen space, even on a foreshortened link.
        o.screen=vec4f(o.along,side*edge.z,edge.z,edge.w);
    }
    o.style=vec4f(mode,c.v0.y,c.f.y,c.f.z);
    o.dye=vec2f(c.g.y,c.v0.z);
    o.pos=world_clip(u.view_proj,base+wu.right.xyz*shift.x-wu.up.xyz*shift.y);
    return o;
}

fn lash_sq(x:f32)->f32 {return x*x;}
fn lash_strip(layer:i32,x:f32,y:f32,lod:f32)->vec4f {
    let tex=textureSampleLevel(lash_strips,lash_repeat,vec2f(x,y),layer,lod);
    return select(vec4f(0.),tex,y>0. && y<1.);
}

fn lash_body(s:f32,d:f32,radius:f32,stop:f32,phase:f32,scale:f32,lod:f32,p:LashDye)->vec4f {
    let x=abs(d);
    let h=1.-smoothstep(0.78*stop,stop,s);
    let thin=(L_THIN+L_TAPER*(1.-s))*scale;
    let g=d/radius;
    let tex=lash_strip(0,s*2.16-phase*4.,0.5+g/11.86,lod);
    let wisps=lash_strip(1,s*1.98+phase*7.,0.5+g/12.9,lod);
    let core=tex.r*tex.a;
    let body=tex.g*tex.a;
    let fibre=wisps.a*wisps.r;
    let hot=h*pow(core,1.58)*1.10;
    let line=(1.-smoothstep(thin*0.48,thin+0.78,x))*(0.93-0.55*h)+(1.-h)*(0.27*core+0.15*fibre);
    let glow=(h*(0.58*exp(-lash_sq(g/2.8))+0.32*exp(-lash_sq(g/5.35)))+0.28*exp(-lash_sq(d/(thin*5.7))))*(1.-smoothstep(L_REACH-1.5,L_REACH,abs(g)));
    let fill=h*(body*0.42+0.32*exp(-lash_sq(g/1.26)))+(1.-h)*(0.24*body+0.31*exp(-lash_sq(d/(2.15*thin))));
    let cover=clamp(hot+line+fibre*0.54,0.,1.);
    let alpha=1.-(1.-0.92*cover)*exp(-1.68*glow);
    let rgb=p.body*fill+p.ice*hot+p.thread*line+p.arc*(fibre*0.38*h)+p.halo*glow;
    return vec4f(rgb,alpha);
}

fn lash_wake(s:f32,d:f32,travel:f32,radius:f32,stop:f32,phase:f32,lod:f32,p:LashDye)->vec4f {
    let reach=104.*(1.-exp(-travel/104.));
    let v=d/max(0.01,reach);
    let envelope=smoothstep(0.,0.067,s)*(1.-smoothstep(min(0.51,0.75*stop),stop,s))*(1.-smoothstep(0.85,1.,d/max(0.01,travel)))*exp(-d/85.)*smoothstep(2.,27.,travel);
    let a=lash_strip(2,s*1.63-phase*3.,0.5+(v-0.75)*0.83,lod);
    let b=lash_strip(2,s*2.39+phase*2.,0.5+(v-0.52)*1.8,lod);
    let soft_band=1.-smoothstep(0.85,1.08,v);
    let crest=exp(-lash_sq((v-0.925)/0.047));
    let sheet=envelope*(0.084+soft_band*(0.65+1.18*a.a+b.a*0.58)+crest*0.84);
    let streak=envelope*(a.g*a.a+0.51*b.g*b.a+crest*0.87);
    let alpha=(1.-exp(-1.14*sheet))*(1.-smoothstep(4.,L_REACH,d/max(radius,0.001)));
    let rgb=p.sheet*sheet+p.halo*(0.54*streak);
    return vec4f(rgb,alpha);
}

fn lash_sprite(mode:i32,st:vec2f,lod:f32,p:LashDye)->vec4f {
    if mode==14 {
        let v=(st-0.5)*6.;
        return vec4f(p.halo*exp(-dot(v,v)),0.);
    }
    var a:vec4f;
    if mode<10 { a=textureSampleLevel(lash_forks,asamp,st,mode-2,lod); }
    else if mode==10 { a=textureSampleLevel(lash_burst,asamp,st,lod); }
    else if mode==11 { a=textureSampleLevel(lash_grip,asamp,st,lod); }
    else if mode==12 { a=textureSampleLevel(lash_spark0,asamp,st,lod); }
    else { a=textureSampleLevel(lash_spark1,asamp,st,lod); }
    let hot=a.r*a.a;
    let halo=(a.a-hot)*1.8;
    let rgb=select(p.flash,p.arc,mode<10)*hot+p.halo*halo;
    return vec4f(rgb,1.-exp(-0.42*halo));
}

// The scene target is display-coded (post.fs_bright linearizes it). Approximate
// sqrt(background^2 * transmission + light) around middle grey for fixed-function
// premultiplied blending. Zero light and zero coverage are an exact identity.
fn lash_encode(light:f32,alpha:f32)->f32 {
    let through=1.-alpha;
    return max(0.,sqrt(0.2025*through+light)-0.45*through);
}
fn lash_lod(dx:vec2f,dy:vec2f,dims:vec2f)->f32 {
    let a=dx*dims;
    let b=dy*dims;
    return max(0.,0.5*log2(max(1.,max(dot(a,a),dot(b,b))))-0.65);
}

@fragment fn fs_lash(i:LashVertex)->FxOut {
    let mode=i32(i.style.x);
    let p=lash_dye(i.dye.x);
    let s=i.screen;
    let dx=dpdx(s.xy);
    let dy=dpdy(s.xy);
    let uv=vec2f(i.along,s.y/max(0.001,s.w));
    let gx=dpdx(uv);
    let gy=dpdy(uv);
    var dye:vec4f;
    if mode==0 {
        let lod=lash_lod(gx,gy,vec2f(3041.28,21.59));
        dye=lash_body(i.along,s.y,s.w,i.style.w,i.style.z,i.dye.y,lod,p);
    } else if mode==1 {
        let lod=lash_lod(dx,dy,vec2f(2620.,3.));
        dye=lash_wake(s.x,s.y,s.z,s.w,i.style.w,i.style.z,lod,p);
    } else {
        var dims=vec2f(512.,256.);
        if mode==10 { dims=vec2f(512.); }
        if mode==11 { dims=vec2f(384.); }
        if mode==12 { dims=vec2f(256.,64.); }
        if mode==13 { dims=vec2f(160.,96.); }
        dye=lash_sprite(mode,s.xy,lash_lod(dx,dy,dims),p);
    }
    let visibility=soft_fade(i.pos,0.055);
    let light=dye.rgb*i.style.y;
    let alpha=dye.a*min(1.,i.style.y);
    let rgb=vec3f(lash_encode(light.r,alpha),lash_encode(light.g,alpha),lash_encode(light.b,alpha));
    return FxOut(vec4f(rgb,alpha)*visibility,vec4f(0.));
}
