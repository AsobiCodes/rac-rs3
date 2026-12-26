// Linear emission masks. White stays white, the pack colours the corona.
@group(1) @binding(12) var coil_paint: texture_2d_array<f32>;
@group(1) @binding(13) var coil_forks: texture_2d<f32>;

fn coil_light(art:vec3f, dye:vec3f, power:f32)->FxOut {
    let white = min(art.r, min(art.g,art.b));
    let peak = max(art.r, max(art.g,art.b));
    let rgb = (vec3f(white) + dye*(peak-white))*power;
    return FxOut(vec4f(rgb,0.), vec4f(min(rgb,vec3f(1.))*0.66*wu.t.z*soft.p.w,0.));
}

fn coil_turn(d:vec2f, a:f32)->vec2f {
    return d*cos(a)+vec2f(-d.y,d.x)*sin(a);
}

fn coil_pigment(st:vec2f, layer:i32, lod:f32)->vec3f {
    let edge = max(abs(st.x-0.5),abs(st.y-0.5));
    return textureSampleLevel(coil_paint,asamp,st,layer,lod).rgb*(1.-smoothstep(0.475,0.5,edge));
}

fn coil_air(i:VOut, pixel:f32)->FxOut {
    let gain = i.col.a*soft_fade(i.pos,0.);
    if i.k.z == K_SEG {
        let w = coil_pigment(i.uv,1,log2(max(pixel*512.,1.)));
        return coil_light(w,i.col.rgb,0.39*gain*(1.-smoothstep(0.,1.,i.uv.x)));
    }
    let d = (i.uv-0.5)*4.85;
    let haze = coil_pigment(d/vec2f(4.85,4.1)+vec2f(0.5,0.47),2,log2(max(pixel*512.*4.85/4.1,1.))).b;
    let r = length(d);
    var art = vec3f(0.);
    if r < 1. {
        let t = wu.t.x*i.fb.y + i.fb.x;
        let a = coil_turn(d,-0.06981+0.045*sin(t*9.))/vec2f(2.03,1.48)+vec2f(0.509,0.52);
        let b = coil_turn(d,0.5585+0.11*cos(t*13.))/vec2f(1.89,1.31)+vec2f(0.5,0.52);
        let lod = log2(max(pixel*512.*4.85/1.76,1.));
        let m = coil_pigment(a,0,lod)+coil_pigment(b,1,lod)*(0.20+0.05*sin(t*23.));
        let scatter = coil_pigment(a,0,lod+2.6);
        let hot = mat3x3f(vec3f(1.16,0.06,0.02),vec3f(0.025,1.03,0.04),vec3f(0.01,0.075,1.31))*m;
        art = (hot*1.23 + scatter*0.68)*(1.-smoothstep(0.895,1.,r));
    }
    return coil_light(art+vec3f(0.,0.,haze*0.37),i.col.rgb,gain);
}

// Receiver-space projection. The incoming horizontal axis unfolds the deck
// from the wall without guessing a world floor height or finding any targets.
fn coil_surface(i:VOut, d:vec3f, sx:vec3f, sy:vec3f)->FxOut {
    let r = length(d)/i.mk.w;
    if r >= 1. { discard; }
    let age = i.fb.w;
    // Pixel area falls with resolution. Test the angle, not an area in square metres.
    let n = unit_or(cross(sx/max(length(sx),1e-10),sy/max(length(sy),1e-10)),vec3f(0.,0.,1.));
    let back = i.fb.xy;
    let along = dot(d.xy,back);
    let sideways = dot(d.xy,vec2f(-back.y,back.x));
    // Keep the centre on the contacted surface despite a small probe offset.
    let flat = smoothstep(0.38,0.83,abs(n.z));
    let h = mix(-d.z,along-d.z,flat);
    let plane = abs(dot(n,d));
    let gate = (1.-smoothstep(0.974,1.,r))*(1.-smoothstep(0.13,0.26,plane/i.mk.w));
    if gate <= 0. { discard; }
    let span = 2.2*i.mk.w;
    let q = vec2f(sideways,h)/span;
    let tremor = sin(vec2f(27.,41.)*r+age*38.)*min(1.,8.*r)*(1.-r);
    let uv = 0.5+q+0.003*tremor*(1.-smoothstep(0.,0.34,age));
    let lod = log2(clamp(max(length(sx),length(sy))*f32(textureDimensions(coil_forks,0).x)/span,1.,16.));
    // One fading low-frequency sheet after the flash. No old frame or repeated strike.
    let sharp = 1.-smoothstep(0.25,0.36,age);
    let envelope = (0.87+0.13*smoothstep(0.,0.16,age))*(1.-smoothstep(0.29,1.,age));
    var arc = vec3f(0.);
    if sharp > 0. {
        arc = textureSampleLevel(coil_forks,asamp,uv,lod).rgb*2.;
    }
    let halo = textureSampleLevel(coil_forks,asamp,uv,max(4.8,lod+1.)).rgb;
    let light = sharp*arc + halo*mix(0.42,1.42,sharp);
    return coil_light(light,i.col.rgb,gate*envelope*i.col.a);
}
