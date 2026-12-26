
// A thin clear pane worn before a face (studio/visor.rs). uv.x = metres to its free edge. Laid over the finished picture; the light it shows is
// that of the room (the probes), read in the mirrored direction: nothing is traced and no old picture is used, so it stands still.
const VISOR_POWER:f32=1.;
fn visor_over(under:vec4f,light:vec3f,weight:f32)->vec4f {
    let w=clamp(weight,0.,1.);
    return vec4f(st_highlights(light)*w+under.rgb*(1.-w),w+under.a*(1.-w));
}
@fragment fn fs_visor(i:VOut)->@location(0) vec4f {
    let step=max(fwidth(i.uv.x),.00001);
    let v=st_axis(u.eye.xyz-i.w);
    var n=st_axis(i.n);
    n=select(n,-n,dot(n,v)<0.);
    let nv=clamp(dot(n,v),0.,1.);
    let family=at_family();
    let gain=select(clamp(st_data[1030u].w,.2,4.),1.,family==0u);
    let least=select(vec3f(.05,.054,.06),vec3f(.4),family==2u);
    let room=max(least,min(vec3f(3.),st_irradiance(i.w,reflect(-v,n)).rgb*gain));
    let near=max(least,min(vec3f(3.),st_irradiance(i.w,n).rgb*gain));
    let bright=max(st_max(room),st_max(near));
    // Milk of the pane itself, thicker where one looks along it.
    var c=visor_over(vec4f(0.),near*.9+.06,(.045+.05*(1.-nv))*VISOR_POWER);
    // The room in it.
    let along=1.-nv;
    c=visor_over(c,room*1.25,(.035+.42*along*along*along*along)*VISOR_POWER);
    // One soft slanted light at the upper side, laid by the normal as the eye sees it, as the game lays its gloss.
    let right=st_axis(cross(vec3f(0.,0.,1.),v)+vec3f(.00001,0.,0.));
    let seen=vec2f(dot(n,right),dot(n,cross(v,right)));
    let q=vec2f(.94*seen.x+.34*seen.y,-.34*seen.x+.94*seen.y)-vec2f(-.36,.16);
    let streak=exp(-q.x*q.x*60.-q.y*q.y*2.6)+.55*exp(-(q.x+.21)*(q.x+.21)*420.-q.y*q.y*3.4);
    c=visor_over(c,vec3f(.35+1.1*bright),.15*streak*VISOR_POWER);
    // The free edge catches the light: 1.8 mm, never thinner in weight than its share of a pixel.
    let lip=clamp((.0018-i.uv.x)/step+.5,0.,1.)*min(1.,.0018/step+.12);
    c=visor_over(c,vec3f(.12)+near*1.5,.42*lip*VISOR_POWER);
    return c*(moby_alpha(i)/128.);
}
