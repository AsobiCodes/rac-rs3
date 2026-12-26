// G37. Distances inside the lens are in black radii. The atlas holds the
// original G36 periodic flow and four G32 strips, with mip gutters.
@group(1) @binding(14) var rift_paint: texture_2d<f32>;

fn rift_card(c: Card, kind: f32, fb: vec4f) -> vec4f {
    if kind == 14.0 { return vec4f(c.b.xyz, c.g.x); }
    if kind == K_SEG && c.g.x == -41.0 { return vec4f(c.f.xy, 41., 0.); }
    return fb;
}

fn rf_g(x: f32) -> f32 { return exp(-x*x); }
fn rf_s(x: f32) -> f32 { return smoothstep(0.,1.,x); }
fn rf_flow(u: f32, v: f32, lod: f32) -> vec3f {
    let uv = vec2f(u + 0.5/1024., (32.5 + 512.*fract(v))/1536.);
    return textureSampleLevel(rift_paint,lash_repeat,uv,lod).rgb;
}

fn rf_matter(u: f32, v: f32, t: f32, lod: f32) -> vec3f {
    let a = rf_flow(u+.29*t-.055*v,.21*v+.38,lod);
    let b = rf_flow(1.7*u+.37*t-.09*v+.016*a.g,.46*v+.32+.026*a.g,lod);
    let warp = .052*(a.g-.5)+.017*(b.g-.5)+.008*(a.b-.5);
    return vec3f(v+warp, .42+.52*a.g+.42*a.r+.14*b.g, .27+.85*b.r+.59*a.r+.34*b.b);
}

fn rf_plasma(m: vec3f, px: f32) -> vec3f {
    let q = m.x;
    let bulk = rf_g((q-.06)/.44)*m.y;
    let hot = rf_g((q+.095)/(.137+.21*px))*(.42*m.y+.53*m.z);
    let strands = (.48*rf_g((q+.28)/(.034+.25*px))+.39*rf_g((q-.137)/(.052+.25*px))
        +.25*rf_g((q-.32)/(.03+.25*px))+.15*rf_g((q-.54)/(.022+.25*px)))*pow(m.z,1.65);
    let haze = rf_g((q-.11)/.60)*pow(m.y,1.6);
    return bulk*vec3f(134,48,194) + hot*vec3f(198,218,156)
        + strands*vec3f(158,103,127) + haze*vec3f(37,8,105);
}

// Two images of the same far face. Broader shoulders at the tangencies.
fn rf_arch(p: vec2f, rho: f32, pin: f32, side: f32, t: f32, px: f32, lod: f32) -> vec3f {
    let horizon = .19*(1.-pin)*rf_g(p.x/1.82);
    let high = p.y < horizon;
    let z = abs(p.y-horizon);
    let apex = 1.+(select(1.24-horizon,1.315+horizon,high)-1.)*(1.-.94*pin);
    let a = vec2f(p.x/(1.43-.39*pin),z/apex);
    let arc = atan2(a.y,select(a.x,1.,all(a==vec2f(0.))))/3.14159265;
    let span = (.47+.32*min(1.3,a.x*a.x))*(1.-.78*pin);
    let v = (length(a)-1.)*apex/span;
    let m = rf_matter(.55*arc+.13*sign(p.y-horizon),v,t,lod);
    let vis = rf_s((rho-1.024)/.125)*rf_s((z+.04)/.28)*select(.425,.975,high)*side*(1.-.27*pin);
    return rf_plasma(m,px/span)*vis;
}

fn rf_lens(p: vec2f, growth: f32, t: f32, px: f32, lod: f32) -> vec4f {
    let rho = length(p);
    let pin = 1.-rf_s((growth-.26)/.74);
    let side = 1.-.19*tanh(1.46*p.x);
    var far = vec3f(0.);
    if rho > 1.024 { far = rf_arch(p,rho,pin,side,t,px,lod); }
    let ring = rho-1.;
    let angle = atan2(p.y,select(p.x,1.,all(p==vec2f(0.))))/6.2831853;
    let flow = rf_flow(angle-t*.36,.32*ring+.15,lod);
    let rim = (.96+.44*flow.g+.23*flow.r)*(.98-.2*tanh(p.x));
    var rgb = rf_g(ring/(.036+.29*px))*rim*vec3f(367,328,391);
    rgb += rf_g(ring/.078)*rim*vec3f(115,31,222);
    rgb += rf_g((ring-.093)/.12)*rf_s(ring/.1)*rim*vec3f(49,12,137);
    rgb += rf_g((ring-.087)/.014)*rim*vec3f(97,52,150);

    // G37's foreground face crosses IN FRONT of the opaque cut.
    let u = p.x/(1.-.55*pin);
    // Warp the approaching face into a bow. Keep the horizon circular
    // and let the remote ends of the disk return to the original plane.
    let bow = rf_g(u/1.48);
    let bend = (.94-.51*pin)*bow+.011*sin(1.9*u+3.*t);
    let width = (.59*rf_g(u/2.33)+.22)*(1.-.69*pin)*(1.-.37*bow);
    let v = (p.y-bend)/width;
    let m = rf_matter(-.099*u-.034*tanh(u),v+.033*sin(3.*u+2.*v+t),t,lod);
    let fall = exp(-.068*pow(abs(u),2.82))*side*(1.-.31*pin);
    let face = rf_plasma(m,px/width)*rf_s((.995-abs(m.x))/.39);
    let trans = 1.-.97*rf_g((m.x+.03)/.42)*min(1.,fall*1.35);
    rgb = ((rgb+far)*trans+face*fall)*rf_s((4.48-rho)/1.07);
    let cut = rf_s((1.05-rho)/(.07+.51*px));
    // Local scatter stays outside the shadow. Keep the centre out of the
    // post glow buffer so the broad blur cannot refill the aperture.
    let shadow = rf_s((.99-rho)/.16)*(1.-rf_g(m.x/.33)*min(1.,fall));
    let scatter = vec3f(64,20,109)*rf_g(ring/.67)+vec3f(21,6,54)*rf_g(rho/2.34);
    return vec4f((rgb+scatter*(1.-shadow))/255.,cut);
}

fn rf_strip(uv: vec2f, row: f32, size: vec2f, lod: f32) -> vec3f {
    if any(abs(uv-.5) >= vec2f(.5)) { return vec3f(0.); }
    let st = (vec2f(0.,row)+uv*size)/vec2f(1024,1536);
    let edge = rf_s(min(uv.x,1.-uv.x)*36.)*rf_s(min(uv.y,1.-uv.y)*16.);
    return textureSampleLevel(rift_paint,asamp,st,lod).rgb*edge;
}

fn rf_wake(uv: vec2f, lod: f32) -> vec3f {
    let v = uv.y-.5;
    let veil = rf_strip(uv,608.,vec2f(1024,224),lod);
    let thread = rf_strip(vec2f(uv.x,.5+v*23./13.),896.,vec2f(1024,160),lod);
    let fleck = rf_strip(uv,1120.,vec2f(512,96),lod);
    let fork = rf_strip(vec2f((uv.x-.76)/.24,.5+v*23./21.),1280.,vec2f(768,192),lod);
    return veil*vec3f(1.13,.58,1.23)+thread*vec3f(.49,.38,.76)
        + fleck*vec3f(.75,.71,1.19)+fork*vec3f(.95,.77,1.22);
}

// Invert the projected logarithmic orbits of G36/G37. Only paint flows along
// these coordinates. No displacement or attraction of a world-space actor.
fn rf_infall(p: vec2f, moving: bool, t: f32, lod: f32) -> vec3f {
    let plane = p/vec2f(1.,.56);
    let r = length(plane);
    if r < .19 || r > 1.57 { return vec3f(0.); }
    let angle = atan2(plane.y,select(plane.x,1.,all(plane==vec2f(0.))));
    let anchor = select(.52,1.12,moving);
    var rgb = vec3f(0.);
    for (var j=0; j<3; j++) {
        if moving && j == 1 { continue; }
        let k = f32(j);
        let start = array<f32,3>(-.86,2.52,1.27)[j]+.19*sin(3.*anchor+k)+1.08*anchor;
        let speed = 1.56+.09*k;
        let radial = log((1.87-.22*k)/r)-.77*anchor;
        let delta = angle-start-speed*radial/2.07;
        let da = delta-6.2831853*round(delta/6.2831853);
        let d = radial/2.07+da*speed/(4.2849+speed*speed);
        if d <= 0. || d >= 1. { continue; }
        let axis = start+speed*d;
        let tangent = vec2f(-2.07*cos(axis)-speed*sin(axis),.56*(-2.07*sin(axis)+speed*cos(axis)));
        let v = -da*r*.56*2.07/max(.001,length(tangent));
        if abs(v) >= .23 { continue; }
        let u = (1.-exp(-2.07*d))/.87381;
        let phase = fract(u-.29*t+.31*k);
        let veil = rf_strip(vec2f(u,.5+v/.38),608.,vec2f(1024,224),lod);
        let strand = rf_strip(vec2f(u,.5+v/.21),896.,vec2f(1024,160),lod);
        let knots = rf_strip(vec2f(phase,.5+v/.46),1120.,vec2f(512,96),lod);
        let power = array<f32,3>(.93,.89,.67)[j]*select(1.,.63,moving);
        rgb += power*((veil*vec3f(.97,.64,1.14)+strand*vec3f(.39,.31,.64))*(1.+.23*cos(phase*6.2831853))
            + knots*vec3f(.85,.72,1.56));
    }
    return rgb;
}

// G37's forty-seven stretched sparks, evaluated in the plane of the paint.
// Stratify by azimuth so each pixel only needs its own lane and its two
// neighbours. The width floor is .56 native pixels, including at a distance.
fn rf_glints(d: vec2f, t: f32, pixel: f32) -> vec3f {
    let q = d/vec2f(1.,.71);
    let r = length(q);
    if r < .22 || r > 1.19 { return vec3f(0.); }
    let step = 6.2831853/47.;
    let turn = 6.2831853*fract(.69*2.71*t/6.2831853);
    let lane = (atan2(q.y,select(q.x,1.,all(q==vec2f(0.))))-turn)/step;
    var glow = 0.;
    for (var j=-1; j<=1; j++) {
        let n = floor(lane)+f32(j);
        let id = n-47.*floor(n/47.);
        let h = fract((id+1.)*vec3f(.618034,.414214,.732051));
        let f = fract(h.x+.69*t);
        let radius = .255+.89*(1.-f)*(1.-f);
        let w = max(.56*pixel,mix(.058,.148,h.y)/33.);
        if abs(radius-r) > 10.*w { continue; }
        let theta = turn+step*(n+.2+.6*h.z);
        let delta = d-radius*vec2f(cos(theta),.71*sin(theta));
        let axis = vec2f(cos(theta+.38),sin(theta+.38));
        let u = dot(delta,axis)/w;
        let v = dot(delta,vec2f(-axis.y,axis.x))/(w*(2.2+2.7*f));
        glow += exp(-u*u-v*v)*pow(max(0.,sin(f*3.14159265)),.72)*mix(.36,1.23,h.z);
    }
    return glow*vec3f(144,118,264)/255.;
}

fn rf_close(p: vec2f, t: f32, lod: f32) -> vec3f {
    let f = rf_flow(.13*p.x-.22*t,.31*p.y+.114*sin(p.x*1.66+t)+.46,lod);
    let v = p.y+.053*sin(2.*p.x+t)+.13*(f.g-.5);
    let fog = rf_g(v/.43)*rf_g(p.x/2.5)*(.23+.93*f.g)*(.23+.97*f.r);
    let sheet = fog*vec3f(141,49,264)+rf_g(v/.075)*rf_g(p.x/2.3)*f.r*vec3f(176,112,251);
    let spark = 1.45*rf_g(p.y/.034)*rf_g(p.x/2.54)+.77*rf_g(p.y/.155)*rf_g(p.x/1.33)+.59*rf_g(length(p)/.82);
    return (.91*sheet+1.41*(spark*vec3f(252,166,337)+rf_g(length(p)/.28)*vec3f(459,449,525)))/255.;
}

fn rift_air(i: VOut, pixel: f32) -> FxOut {
    let alpha = soft_fade(i.pos,0.)*i.col.a;
    if alpha <= 0. { discard; }
    var art = vec4f(0.);
    var bloom = .65;
    if i.k.z == K_SEG {
        let uv = vec2f(mix(i.fb.x,i.fb.y,i.uv.x),i.uv.y);
        art = vec4f(rf_wake(uv,clamp(log2(max(pixel*224.,1.)),0.,5.)),0.);
    } else {
        let d = (i.uv-.5)*3.2;
        let moving = i.fb.z > .5;
        let a = select(.20943951,.22689280,moving);
        let p = (cos(a)*d+sin(a)*vec2f(-d.y,d.x))/.206;
        let px = pixel*3.2/.206;
        let lod = clamp(log2(max(px*115.,1.)),0.,5.);
        let t = wu.t.x+i.fb.w;
        if i.fb.y > .5 {
            art = vec4f(rf_close(p,t,lod),0.);
        } else {
            if length(p) < 4.48 { art = rf_lens(p,i.fb.x,t,px,lod); }
            let knots = rf_glints(d,t,3.2*pixel)*select(1.,.63,moving);
            let pull = knots+rf_infall(d,moving,t,clamp(log2(max(pixel*1536.,1.)),0.,5.));
            art = vec4f(art.rgb+(1.-art.a)*pull,art.a);
            bloom = 0.;
        }
    }
    let peak = max(art.r,max(art.g,art.b));
    let chroma = peak-min(art.r,min(art.g,art.b));
    let dye = max(vec3f(0.),art.rgb+chroma*(i.col.rgb-1.));
    let rgb = dye*(peak/max(.00001,max(dye.r,max(dye.g,dye.b))))*alpha;
    return FxOut(vec4f(rgb,min(1.,art.a*alpha)),vec4f(min(rgb,vec3f(1.))*bloom*wu.t.z*soft.p.w,0.));
}
