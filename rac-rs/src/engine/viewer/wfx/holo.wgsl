// Field plane stays on the PAL axes. Curvature is optical, never a larger hit volume.
fn holo_vertex(c: Card, vi: u32) -> VOut {
    var o: VOut;
    let q = corner(vi);
    let p = c.p0.xyz + 0.5*(c.b.xyz*(c.m.z*q.x) + vec3f(0.,0.,c.m.w*q.y));
    o.pos = world_clip(u.view_proj,p);
    o.wp = vec4f(p,1.);
    o.uv = q;
    o.cell = vec4f(0.,0.,1.,0.);
    o.k = vec4f(1.,0.54,17.,0.);
    o.col = c.c0;
    o.mk = vec4f(c.g.x,c.m.w/max(c.m.z,0.001),c.f.w,c.g.z);
    o.fb = c.c1;
    return o;
}

// Same G34 arc as the accepted G45 proof. Preserve all 1536 columns in
// three padded rows. Only its intensity is sampled. PAL supplies the hue.
fn holo_arc(st: vec2f, aa: f32) -> f32 {
    let u = 3.*clamp(st.x,0.,0.99999);
    let lod = clamp(log2(max(1.,640.*aa)),0.,4.);
    let inset = 0.5*exp2(lod);
    let x = clamp(fract(u)*512.,inset,512.-inset);
    let y = floor(u)*170.+5.5+159.*clamp(st.y,0.,1.);
    let arc = textureSampleLevel(coil_paint,asamp,vec2f(x,y)/512.,19,lod).b;
    return arc*(1.-smoothstep(0.39,0.5,abs(st.y-0.5)))*(1.-smoothstep(0.01,0.04,aa));
}

fn holo_air(i: VOut, gx: vec2f, gy: vec2f) -> FxOut {
    let q = i.uv;
    let r = length(q);
    if r > 1. { discard; }
    let metric = vec2f(1.,i.mk.y);
    let pitch = abs(i.mk.x);
    let pixel = max(0.0001,max(length(gx*metric),length(gy*metric)));
    let aa = max(0.001,max(length(gx),length(gy)));
    let t = wu.t.x;
    let crown = sqrt(max(0.,1.-r*r));
    let plane = q*metric;
    let grid = plane*vec2f(1.+0.021*r*r,1.07)*pitch;
    let cell = wfx_cell(grid);
    let seed = dot(cell.xy,vec2f(3.41,4.27));
    let current = 0.5+0.5*sin(seed+2.6*t+1.6*sin(3.*r-t));
    let width = 0.011*i.mk.w;
    let filterWidth = max(width,0.56*pixel*pitch);
    let resolve = 1.-smoothstep(0.22,0.52,pixel*pitch);
    let wire = exp2(-pow(abs(cell.z)/filterWidth,2.))*width/filterWidth*resolve;
    let fringe = exp2(-138.*cell.z*cell.z)*resolve;
    let rimWidth = max(0.008,0.61*aa);
    let outer = exp2(-pow(abs(r-0.992)/rimWidth,2.))*0.008/rimWidth;
    let inner = exp2(-pow(abs(r-0.955)/max(0.005,aa),2.))*resolve;
    let halo = exp2(-166.*(r-1.)*(r-1.));
    let phase = dot(plane,vec2f(6.3,9.7))+crown*9.-t*1.7;
    let light = i.col.rgb;
    let hot = mix(light,vec3f(1.),0.32);
    var rgb = vec3f(0.);
    if i.mk.x >= 0. {
        let filament = holo_arc(0.5+q*vec2f(0.5,-0.5),aa);
        let film = 0.024+0.043*(1.-crown)+0.014*current+0.009*sin(phase)+0.022*filament;
        rgb = light*(film+0.115*fringe+0.32*halo+wire*(0.39+0.26*current));
        rgb += hot*(1.64*outer+0.37*inner+0.15*wire*current);
        if r > 0.88 {
            let turn = atan2(-q.y,q.x)*0.15915494+0.5;
            let arc = holo_arc(vec2f(turn,0.5+5.*(r-0.98)),aa);
            rgb += light*(arc*halo*(0.81+0.19*sin(t*4.+turn*25.13274)));
        }
    }
    let age = (t-i.fb.w)/max(0.18,i.mk.z);
    if i.fb.w > -99. && age >= 0. && age < 1. {
        let delta = (q-i.fb.xy)*metric;
        let d = length(delta);
        let wave = exp2(-430.*pow(abs(d-0.94*age),2.));
        let spark = exp2(-132.*d*d)+0.46*exp2(-22.*d*d-2500.*delta.y*delta.y);
        rgb += hot*(wave*(0.12+wire+fringe*0.42)+spark*4.*exp2(-9.*age))*(1.-age);
    }
    rgb *= i.col.a*(1.-smoothstep(1.-min(aa,0.2),1.,r));
    return FxOut(vec4f(rgb,0.),vec4f(rgb*i.k.y*wu.t.z*soft.p.w,0.));
}
