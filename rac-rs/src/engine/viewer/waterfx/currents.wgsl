// RG = signed height gradients, B = scattering density, A = foam / hot seams.
// Mip selection uses world footprint, including grazing angles and minification.
@group(0) @binding(15) var flow_chart: texture_2d_array<f32>;
@group(0) @binding(16) var flow_repeat: sampler;
// Heading of the view and how steep it looks on the water (set by the water pass; 1,0,1 = seen from above).
var<private> flow_view: vec3f = vec3f(1.,0.,1.);
fn chart(layer: i32, uv: vec2f, foot: f32) -> vec4f {
    let mip = clamp(log2(max(1., 512.*foot))+FLOW_STEP, 0., 10.);
    return textureSampleLevel(flow_chart, flow_repeat, uv, layer, mip);
}
fn brine_map(p: vec2f, t: f32, fp: f32, icy: bool) -> vec4f {
    let u = p * .102 + t*vec2f(-.025,.013);
    let primary = chart(3, u, fp*.102);
    let drift = (primary.xy-.5)*.021;
    let v = vec2f(-p.y,p.x) * .17 + t*vec2f(.021,-.014) + drift;
    let crosswind = chart(select(3,6,icy), v, fp*.17);
    let slope = (primary.xy-.5)*.071 + (crosswind.yx-.5)*vec2f(.042,-.042);
    return vec4f(slope, (primary.z-.42)*.33+(crosswind.z-.4)*.16,
        .26*primary.a + crosswind.a*select(.21,.56,icy));
}
fn magma_map(p: vec2f, t: f32, fp: f32) -> vec4f {
    let q = p-LAVA_FLOW*t;
    let igneous = chart(2, q*.076, fp*.076);
    let uv = vec2f(dot(q,vec2f(.091,.118)),dot(q,vec2f(-.118,.091)));
    let veins = chart(2, uv+.022*(igneous.xy-.5)+t*vec2f(.006,-.009),fp*.149);
    let heat = igneous.b*.63 + veins.b*.37;
    let seam = saturate(igneous.a*.8+veins.a*(.13+.34*igneous.b));
    return vec4f((igneous.xy-.5)*.16 + (veins.xy-.5)*.056,heat,seam);
}
fn foundry_map(p: vec2f, t: f32, fp: f32, poured: bool) -> vec4f {
    let uv = p*select(.13,.097,poured) + t*vec2f(.024,-.027);
    let stream = chart(select(4,5,poured), uv, fp*.13);
    let glaze = chart(5, vec2f(p.y,-p.x)*.193 + (stream.xy-.5)*.046 + t*vec2f(.013,.041), fp*.193);
    let slope = .133*(stream.xy-.5) + vec2f(-.058,.058)*(glaze.yx-.5);
    return vec4f(slope,stream.b*.76+glaze.b*.24,stream.a+.24*glaze.a);
}

// Refraction only between samples of the same exposed sheet. Behind the
// swimmer a different surface, or a gap at the wall, supplies no pigment.
fn slurry_sample(p: vec3f, offset: vec2f, mid: vec2f) -> vec3f {
    let uv = project(p + vec3f(offset,0.)).xy;
    var at = mid;
    if(all(uv >= vec2f(0.)) && all(uv < vec2f(1.))) {
        let v = wpos_at(vec2i(uv*w.size.xy));
        if((u32(v.a-.5)&63u)==57u && abs(v.z-p.z)<.2 && pic_ok(uv)) { at=uv; }
    }
    return to_linear(textureSampleLevel(scene,lsamp,at,0.).rgb);
}
// Slow viscous flow with an independently moving surface film. Unlike a
// luminance-only treatment, the reflection retains the colour of the hit.
fn slurry(p: vec3f, view: vec3f, dist: f32, fp: f32, jit: f32, uv0: vec2f, detail: f32) -> vec3f {
    let t = w.eye.w;
    let flow = vec2f(.086,-.097);
    let field = chart(0,(p.xy-t*flow)*.079,fp*.079);
    let swirl = (field.rg-.5)*.068;
    let turns = vec2f(dot(p.xy,vec2f(.120,.082)),dot(p.xy,vec2f(-.082,.120)));
    let fold = chart(0, turns+swirl+t*vec2f(-.018,.005),fp*.146);
    let film = chart(1,(p.xy-t*flow*1.35)*.139 + .52*swirl,fp*.139);
    let wind = vec2f(.825,.565);
    let slope = .106*(field.xy-.5) + .073*((fold.x-.5)*wind + (fold.y-.5)*vec2f(-wind.y,wind.x));
    let shallow = smoothstep(.16,.68,field.z*.67+fold.z*.33);
    let cluster = smoothstep(.28,.91,film.z)*(.12+.88*shallow);
    let close = 1.-smoothstep(.028,.114,fp);
    var rings = vec3f(0.);
    var wake = vec3f(0.);
    var dome = vec3f(0.);
    if (fp < .114) {
        rings = rings_at(p,fp);
        wake = wake_at(p,fp,flow,t*.2);
        dome = sludge_bubble(p.xy-flow*t*.82,t);
    }
    let scum = (film.xy-.5)*(.12+.095*shallow);
    let bends = close*(.28*dome.xy+.47*rings.xy+.5*wake.xy);
    let capillary = slope + scum + bends;
    let n = normalize(vec3f(-capillary,1.));
    let broad = normalize(vec3f(-slope-scum*.46-bends*.6,1.));
    let raw = slurry_sample(p,capillary*.35,uv0);
    // Keep the receiver's palette and illumination. Reduce the old broad
    // gain blotches where new pigment is visible. No fixed green tint.
    let density = field.z*.58+fold.z*.42;
    let streak = saturate(.76*field.a+.52*fold.a*(.25+shallow));
    let pigment = .67 + .48*density + .22*shallow;
    let lum = luma(raw);
    let paint = raw * mix(1.,clamp(.42/max(.01,lum),.56,1.32),.34*smoothstep(.04,.18,lum));
    let mist = saturate(.56*cluster + .39*film.a + .55*dome.z*close);
    let body = paint * pigment * (1.-.41*mist) * (1.-.173*cos(fold.b*12.+.73*t)*streak);
    let glint = mix(paint,vec3f(luma(paint)),.43)*(.6*streak+.65*mist+.24*dome.z);
    let foam = saturate(.71*film.a*(.35+.65*shallow));
    // What rings and wakes stir up is the slime's own paint, brighter; no white.
    let stirred = saturate(.27*rings.z+.47*wake.z)*close;
    let residue = glint + foam*mix(paint,vec3f(.43),.52)*.69 + stirred*paint*.45;
    let air = mix(w.fog.rgb,paint,.11);
    let reflected = lq_reflect(p,broad,view,dist,jit,air,.004);
    let cosine = saturate(dot(broad,view));
    let fres = (.153+.68*pow(1.-cosine,4.2))*(1.-.54*cluster);
    let scatter = 1.-smoothstep(27.,94.,dist);
    let key = select(normalize(vec3f(.25,-.36,.91)),w.sun.xyz,w.sun.w>0.);
    let halfV = normalize(key+view+vec3f(.0,.0,.0001));
    let gloss = pow(saturate(dot(n,halfV)),mix(132.,32.,cluster));
    let shine = (.035+.27*saturate(w.sun.w))*(1.-cluster*.68)*gloss;
    let sheen = mix(vec3f(1.),paint,.27)*(shine+.067*foam*close);
    let lit = body + residue*scatter*(.74+.26*detail) + sheen;
    // Rings and wakes stand up as thick folds: light on the side toward the key light, darker on the other.
    let fold_at = close*(1.5*rings.xy+1.3*wake.xy);
    let relief = 1.-clamp(dot(fold_at,normalize(key.xy+vec2f(.001,0.))),-.55,.4);
    return (mix(lit,reflected*1.09+lit*.13,fres) + paint*.055)*relief;
}

// A broken cooling skin on a hot metal bath. The oxide moves with
// the slow roll. Liquid seams remain warm under an overcast sky.
fn alloyFold(p:vec2f,t:f32,fp:f32,metal:vec4f,raw:vec3f)->vec3f {
    let v=.053*(p+t*vec2f(.27,-.32))+.037*metal.xy;
    let scale=1.-smoothstep(.064,.61,fp);
    let skin=chart(2,v,.053*fp);
    let opened=saturate(skin.a*.72+metal.a*.38+.21*skin.b);
    let wide=smoothstep(.35,.76,opened)*(.12+.88*scale);
    let thread=smoothstep(.68,.95,opened)*scale;
    let heat=saturate(.37*skin.b+.35*metal.b+.28*metal.a);
    let whorl=smoothstep(.31,.77,heat+.16*skin.a);
    let tint=clamp(raw/max(.013,max(raw.r,max(raw.g,raw.b))),vec3f(0.),vec3f(1.));
    let copper=vec3f(1.,.207,.035)*(.4+.47*heat)+.122*tint;
    let jet=(.038+.142*whorl)*wide+.49*thread*whorl;
    let rolling=(.43+.58*metal.b+.08*skin.b+.079*metal.a)*raw;
    let oxidation=rolling*mix(vec3f(.93,.8,.82),vec3f(1.16,.83,.5),whorl);
    let core=vec3f(1.,.68,.22)*.36*thread*thread*(.31+.69*heat);
    return oxidation*(.76+.31*whorl)+copper*jet+core;
}
