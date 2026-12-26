// Binding 12 carries three Coil layers, then the live actor paintings.
// Kind 14 and signed segment -44 only. Keep the existing two WFX passes.
fn painted_vertex(c: Card, vi: u32) -> VOut {
    let layer = c.f.x;
    if layer == 9. {
        var shell = vs_mark(c,vi,0.,0.);
        shell.fb = vec4f(c.b.xy,44.,c.b.z);
        shell.cell = c.c1;
        shell.col = c.c0;
        return shell;
    }
    let q = corner(vi);
    let p = c.p0.xyz;
    let r = 0.5*c.m.z;
    var o: VOut;
    var uv = vec2f(0.5+q.x*0.5,0.5-q.y*0.5);
    var w = p + r*(wu.right.xyz*q.x+wu.up.xyz*q.y);
    if c.g.x == -44. {
        // Adjacent spans use the same end tangent even at a corner.
        let end = q.x > 0.;
        let t = select(c.c1.xyz,c.f.yzw,end);
        let centre = select(p,c.b.xyz,end);
        let side = unit_or(cross(t,wu.eye.xyz-centre),wu.up.xyz);
        w = centre + side*(q.y*r);
        uv.x = select(c.c1.w,c.g.z,end);
    } else {
        if layer == 7. {
            w = p + r*(q.x*c.b.xyz+q.y*c.c1.xyz);
            uv += vec2f(-0.04,0.01);
        }
        // Keep the projection but move depth to the near side of the
        // live model envelope so the artwork can light the visible mesh.
        let d = distance(p,wu.eye.xyz);
        w = mix(w,wu.eye.xyz,min(0.45,r*c.f.w/max(d,0.001)));
    }
    o.pos = world_clip(u.view_proj,w);
    o.wp = vec4f(w,1.);
    o.col = vec4f(c.c0.rgb,c.c0.a*near_fade(r/max(distance(p,wu.eye.xyz),0.001),layer == 5.,16.));
    o.k = vec4f(1.,1.,16.,0.);
    o.uv = uv;
    o.cell = vec4f(0.,0.,1.,layer);
    o.mk = vec4f(p,r);
    o.fb = vec4f(c.f.yz,0.,0.);
    return o;
}

fn painted_light(rgb:vec3f)->FxOut {
    return FxOut(vec4f(rgb,0.),vec4f(min(rgb,vec3f(1.))*0.66*wu.t.z*soft.p.w,0.));
}

// Keep the white igniter, copper shoulder and smoke detail. Only the
// chromatic part takes the launch dye, including the selected light.
fn painted_dye(art:vec3f,hue:vec3f)->vec3f {
    let lo = min(art.r,min(art.g,art.b));
    let hi = max(art.r,max(art.g,art.b));
    let body = clamp((art.g-lo)/max(hi-lo,0.001),0.,1.);
    return vec3f(lo)+(hi-lo)*mix(hue,sqrt(hue),body);
}

fn painted_air(i:VOut,gx:vec2f,gy:vec2f)->FxOut {
    let layer = i32(i.cell.w);
    // G35 ember origin is at (0.068,0.86) in the painting. The last
    // vertex of the strip is the live foot, not the older anchor.
    let uv = select(i.uv,vec2f(1.-0.932*i.uv.x,i.uv.y+0.36),layer == 12);
    let lod = log2(max(1.,512.*max(length(gx),length(gy))));
    let raw = textureSampleLevel(coil_paint,asamp,clamp(uv,vec2f(0.),vec2f(1.)),layer+6,lod).rgb;
    let border = 1.-smoothstep(0.475,0.5,max(abs(uv.x-0.5),abs(uv.y-0.5)));
    let power = i.col.a*border;
    if layer == 5 {
        // The preview mixed soot over a cleaned plate. Only scatter light
        // here. Darkening would also mask still-unclassified retail draws.
        let density = pow(min(raw.r*255./87.,1.),0.58);
        let mist = raw*vec3f(0.69,0.75,0.88)+vec3f(14.,11.,12.)/255.;
        return FxOut(vec4f(mist*power*density*0.52,0.),vec4f(0.));
    }
    if layer == 7 { return disc_face(i,raw,power); }
    if layer == 8 { return painted_light(painted_dye(raw*vec3f(3.12,0.93,0.62),i.col.rgb)*power); }
    if layer == 11 { return painted_light(painted_dye(raw*vec3f(1.65,0.84,0.40),i.col.rgb)*power); }
    if layer == 12 { return painted_light(painted_dye(raw,i.col.rgb)*1.85*power); }
    var gain = vec3f(1.65,1.34,0.88);
    if layer == 4 { gain = vec3f(1.62,1.17,0.71); }
    if layer == 6 { gain = vec3f(1.32,0.89,0.53); }
    return painted_light(painted_dye(raw,i.col.rgb)*gain*power);
}
