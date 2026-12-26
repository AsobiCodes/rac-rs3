// G33 combustion painting. The black matte contributes zero to both targets.
@group(1) @binding(15) var storm_art: texture_2d<f32>;

fn storm_cut(uv: vec2f, origin: vec2f, size: vec2f, dx: vec2f, dy: vec2f) -> vec3f {
    if any(uv <= vec2f(0.)) || any(uv >= vec2f(1.)) { return vec3f(0.); }
    // Sixteen texels of clear matte on either side of interior boundaries.
    // Cap the footprint so even a distant jet cannot pick up a flare.
    let lod = clamp(log2(max(1., max(length(dx*size), length(dy*size)))), 0., 4.);
    let at = (origin + uv*size) / vec2f(1152.,768.);
    let rim = max(abs(uv.x-0.5), abs(uv.y-0.5));
    return textureSampleLevel(storm_art, asamp, at, lod).rgb * (1.-smoothstep(0.48,0.5,rim));
}

fn storm_turn(d: vec2f, angle: f32) -> vec2f {
    return d*cos(angle) + vec2f(d.y,-d.x)*sin(angle);
}

fn storm_paint(i: VOut, dx: vec2f, dy: vec2f) -> FxOut {
    let code = min(7., -42. - i.cell.w);
    let high = code >= 4.;
    let piece = code % 4.;
    let start = max(0., -49. - i.cell.w);
    let stop = select(1.,i.k.y,code == 7.);
    let uv = vec2f(mix(start,stop,i.uv.x),i.uv.y);
    let d = uv - 0.5;
    var art = vec3f(0.);
    if piece == 3. {
        let grad = vec2f(stop-start,1.);
        let line = storm_cut(vec2f(uv.x*0.971,uv.y),vec2f(64.,0.),vec2f(1024.,128.),dx*grad,dy*grad);
        let narrow = select(28./7.5,47./12.,high);
        let gas_uv = vec2f(select(uv.x,1.-uv.x,high),0.5+d.y*narrow);
        let k = vec2f(stop-start,narrow);
        let gas = storm_cut(gas_uv,vec2f(64.,160.),vec2f(1024.,160.),dx*k,dy*k);
        art = line*select(vec3f(1.73,1.38,0.87),vec3f(1.74,1.53,0.98),high)
            + gas*select(vec3f(1.04,0.76,0.35),vec3f(1.13,0.91,0.44),high);
    } else if piece == 0. {
        let turn = radians(select(-12.,8.,high));
        let f = storm_turn(d,turn)*vec2f(1.45,1.45/0.93)+vec2f(0.508,0.5);
        let s = storm_turn(d,turn+radians(12.))*vec2f(1.,1.45/1.42)+0.5;
        let flash = storm_cut(f,vec2f(0.,352.),vec2f(384.),dx*1.45,dy*1.45);
        let flecks = storm_cut(s,vec2f(416.,352.),vec2f(384.),dx,dy);
        art = (flash*vec3f(1.62,1.48,1.10)+flecks*vec3f(1.46,1.29,0.94))*select(0.79,1.,high);
    } else {
        let k = select(62./17.,64./16.,high);
        let h = storm_turn(d,radians(select(24.,10.,high)))*k+vec2f(0.5,0.501);
        let pin = storm_cut(h,vec2f(832.,352.),vec2f(320.),dx*k,dy*k);
        art = pin*vec3f(1.65,1.34,0.88)*select(0.92,1.,high);
        if piece == 2. || high {
            let s = storm_turn(d,radians(select(-14.,-13.,high)))*vec2f(1.,select(62./51.,64./61.,high))+0.5;
            let sparks = storm_cut(s,vec2f(416.,352.),vec2f(384.),dx,dy);
            art += sparks*select(vec3f(1.68,1.28,0.97),vec3f(1.29,1.09,0.61),high);
        }
    }
    // Retain the achromatic core. Recolour the actual chroma and lamp
    // together, without multiplying the gold painting by gold a second time.
    let core = min(art.r,min(art.g,art.b));
    let peak = max(art.r,max(art.g,art.b));
    let gain = max(i.col.r,max(i.col.g,i.col.b));
    let rgb = (vec3f(core*gain)+(peak-core)*i.col.rgb)*i.col.a;
    return FxOut(vec4f(rgb,0.), vec4f(clamp(rgb*wu.t.z*soft.p.w,vec3f(0.),vec3f(1.)),0.));
}
