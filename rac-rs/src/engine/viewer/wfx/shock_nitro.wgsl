// Authored linear masks on the original shot coordinates. Live metadata is flat.
// Phase modulates radiance only. No trajectory extrapolation.
fn sn_sample(st: vec2f, layer: i32, lod: f32) -> vec3f {
    let edge = max(abs(st.x-0.5), abs(st.y-0.5));
    return textureSampleLevel(coil_paint, asamp, clamp(st,vec2f(0.),vec2f(1.)), 3+layer, lod).rgb
        * (1.-smoothstep(0.476,0.5,edge));
}

// The fragment masks store the white-hot thread, dyed sheath and sparks
// separately. Changing the palette never changes the collision fan.
fn sn_head(i:VOut,q:vec2f,lod:f32,layer:i32)->vec3f {
    let dye=i.col.rgb;
    let white=mix(dye,vec3f(1.),.84);
    if layer==2 {
        let age=1.-i.fb.y;
        let s=sn_sample(coil_turn(q,.42*age)+.5,2,lod);
        return (white*.98*s.r+dye*.61*s.g+mix(dye,white,.42)*.88*s.b)
            *(1.-smoothstep(.0,.83,age));
    }
    let left=clamp(-i.fb.z,0.,1.);
    let age=1.-left;
    let p=coil_turn(q,i.fb.y+.34*age);
    let s=sn_sample(p+.5,1,lod);
    let scale=mix(1.48,.93,age);
    let hot=sn_sample(p*scale+.5,1,lod+log2(scale));
    let sparkle=hot.b*mix(white,dye,.47)*1.44;
    if layer==6 {
        return sparkle*.91+dye*(s.g*.19+hot.r*.31);
    }
    return white*s.r*(.79+.41*left)+dye*s.g*.47+sparkle;
}

fn shock_nitro(i: VOut, gx: vec2f, gy: vec2f) -> FxOut {
    let layer = i32(i.fb.x);
    let q = i.uv-0.5;
    let lod = log2(max(1.,512.*max(length(gx),length(gy))));
    var col = vec3f(0.);
    if layer==0 {
        let paint=sn_sample(i.uv,0,lod);
        let rim=select(mix(i.col.rgb,vec3f(1.),.52),vec3f(1.,i.fb.y,-i.fb.z),i.fb.y>0.);
        let pulse=.65+.35*cos(9.42*i.uv.x-27.*wu.t.x);
        let core=mix(i.col.rgb,vec3f(1.),.66);
        col=core*paint.r*.88+i.col.rgb*paint.g*.49+rim*paint.b*(.31+.46*pulse);
    } else if layer<=2 || layer==6 {
        col=sn_head(i,q,lod,layer)*(1.-smoothstep(.427,.5,length(q)));
    } else if layer==3 {
        let uv = coil_turn(q,0.279253)+vec2f(0.504,0.491);
        let lens = sn_sample(uv,3,lod)*vec3f(1.32,1.08,0.97);
        col = lens + sn_sample(uv,3,lod+2.6)*vec3f(0.23,0.09,0.018);
    } else if layer==4 {
        let uv = vec2f(mix(i.fb.y,-i.fb.z,i.uv.x),i.uv.y);
        let scale = vec2f(abs(-i.fb.z-i.fb.y),1.);
        let level = log2(max(1.,512.*max(length(gx*scale),length(gy*scale))));
        col = sn_sample(uv,4,level)*vec3f(2.15,1.24,0.82);
    } else {
        let uv = coil_turn(q,-0.872665)*vec2f(2.,3.65)+vec2f(0.068,0.86);
        col = sn_sample(uv,5,lod+1.)*1.25;
    }
    let rgb = col*(i.col.a*soft_fade(i.pos,0.));
    return FxOut(vec4f(rgb,0.),vec4f(min(rgb,vec3f(1.))*0.66*wu.t.z*soft.p.w,0.));
}
