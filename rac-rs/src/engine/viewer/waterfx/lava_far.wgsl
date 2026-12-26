
// Molten lava at every distance: the plates grow with the size of a pixel, so the cracks stay to the horizon.
fn alloyPlates(p:vec2f,t:f32,fp:f32,step:f32)->vec4f {
    let size=.053*exp2(-step);
    return chart(2,size*(p+t*vec2f(.27,-.32))+step*vec2f(.37,.19),size*fp);
}
fn alloyFold(p:vec2f,t:f32,fp:f32,metal:vec4f,raw:vec3f)->vec3f {
    let far=clamp(log2(max(fp,1e-4)/.09),0.,6.);
    let near=floor(far);
    let skin=mix(alloyPlates(p+.7*metal.xy,t,fp,near),alloyPlates(p+.7*metal.xy,t,fp,near+1.),smoothstep(.25,.75,far-near));
    let opened=saturate(skin.a*.72+metal.a*.38+.21*skin.b);
    let wide=smoothstep(.35,.76,opened);
    let thread=smoothstep(.68,.95,opened);
    let heat=saturate(.37*skin.b+.35*metal.b+.28*metal.a);
    let whorl=smoothstep(.31,.77,heat+.16*skin.a);
    let copper=vec3f(1.,.11,.016)*(.4+.47*heat);
    let jet=(.015+.055*whorl)*wide+.23*thread*whorl;
    let core=vec3f(1.,.32,.06)*.09*thread*thread*(.31+.69*heat);
    let rolling=(.43+.58*metal.b+.08*skin.b+.079*metal.a)*raw;
    return rolling*mix(vec3f(.8,.6,.55),vec3f(1.1,.7,.45),whorl)+copper*jet+core;
}
