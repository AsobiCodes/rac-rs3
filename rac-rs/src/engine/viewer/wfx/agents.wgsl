// Scene depth is shared with the existing mark pass. Restrict illumination
// to the unit envelope, reject the supporting plane and facing-away ports.
fn agent_shell(i:VOut,sp:vec3f,sx:vec3f,sy:vec3f)->FxOut {
    let d = sp-i.mk.xyz;
    let r = i.mk.w;
    let up = i.cell.xyz;
    let right = i.fb.xyw;
    let back = unit_or(cross(up,right),vec3f(0.));
    let eye = unit_or(wu.eye.xyz-i.mk.xyz,back);
    let height = d.z+i.cell.w;
    let facing = smoothstep(0.,0.46,dot(back,eye));
    let n = unit_or(cross(sx/max(length(sx),1e-10),sy/max(length(sy),1e-10)),vec3f(0.));
    let envelope = (1.-smoothstep(0.87,1.,length(d)/r))*smoothstep(0.,0.08,height/r);
    let surface = 1.-smoothstep(0.76,0.98,abs(dot(n,up)));
    let local = vec2f(dot(d,right),-dot(d,up))/r;
    let st = vec2f(0.5,0.57)+local/vec2f(1.44,1.16);
    let feet = vec2f(0.5+local.x/1.49,1.-height/(0.78*r));
    let spread = max(length(sx),length(sy))/r;
    let lod = log2(max(1.,512.*spread));
    let steel = textureSampleLevel(coil_paint,asamp,clamp(st,vec2f(0.),vec2f(1.)),15,lod).rgb;
    let boots = textureSampleLevel(coil_paint,asamp,clamp(feet,vec2f(0.),vec2f(1.)),16,lod).rgb;
    let housing = 1.-smoothstep(0.46,0.5,max(abs(st.x-0.5),abs(st.y-0.5)));
    let soles = 1.-smoothstep(0.46,0.5,max(abs(feet.x-0.5),abs(feet.y-0.5)));
    let ports = smoothstep(0.18,0.57,steel.r-steel.b);
    let casing = steel*0.34+painted_dye(steel,i.col.rgb)*ports*1.52;
    let lit = casing*housing*facing+painted_dye(boots,i.col.rgb)*soles*0.64;
    return painted_light(lit*surface*envelope*i.col.a);
}
