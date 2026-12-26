// The fine structure of every water: ripples, light net and foam out of two pictures (layers 7 and 8 of the shared flow pictures),
// laid over each other in several sizes and turns that never meet again, moved against each other. Read along the slant of the
// view, so it stays sharp near the camera at a flat angle and is calm far away.
// slope = height gradient, net = light on the bed (mean 1), lace = foam 0..1, bubble = its fine grain.
struct WaterFine{slope:vec2f,net:f32,lace:f32,bubble:f32}
fn waterTap(layer:i32,p:vec2f,turn:vec2f,tiles:f32,go:vec2f,across:vec2f,along:vec2f)->vec4f{
    let side=vec2f(-turn.y,turn.x);
    let c=textureSampleGrad(FINE_MAP,FINE_WRAP,vec2f(dot(p,turn),dot(p,side))*tiles+go,layer,
        vec2f(dot(across,turn),dot(across,side))*tiles,vec2f(dot(along,turn),dot(along,side))*tiles);
    let s=(c.xy-.5)*7.14;
    return vec4f(s.x*turn+s.y*side,c.z*c.z*6.,c.w);
}
// near, wide = a pixel across the view and along it, on the water, in metres; dir = heading of the view.
fn waterFine(p:vec2f,t:f32,near:f32,wide:f32,dir:vec2f)->WaterFine{
    if(wide>1.6 || textureNumLayers(FINE_MAP)<9u){return WaterFine(vec2f(0.),1.,.26,.3);}
    let across=vec2f(-dir.y,dir.x)*near;
    let along=dir*wide;
    let gust=textureSampleLevel(FINE_MAP,FINE_WRAP,p*.0197+t*vec2f(.0041,-.0027),7,5.).w;
    let wind=mix(.62,1.4,smoothstep(.12,.42,gust));
    let a=waterTap(7,p,vec2f(.955,.296),.189,t*vec2f(.051,.019),across,along);
    let b=waterTap(7,p,vec2f(-.505,.863),.149,t*vec2f(.043,-.031)+a.xy*.006,across,along);
    let c=waterTap(8,p,vec2f(.697,-.717),.527,t*vec2f(.104,.047)+a.xy*.012,across,along);
    let broad=1.-smoothstep(.16,1.4,wide);
    let mid=1.-smoothstep(.035,.26,wide);
    let close=1.-smoothstep(.007,.05,wide);
    var slope=(a.xy+b.xy)*.034*broad+c.xy*.032*mid*wind;
    var bubble=c.w;
    if(close>0.){
        let d=waterTap(8,p,vec2f(.170,.985),1.41,t*vec2f(.097,.121)+c.xy*.014,across,along);
        slope+=d.xy*.025*close*wind;
        bubble=mix(c.w,d.w,close);
    }
    let web=mix(1.,.78*min(a.z,b.z)*1.55+.22*c.z,broad);
    return WaterFine(slope*mix(.8,1.12,wind-.4),web,mix(.26,max(a.w,b.w*.8),mid),bubble);
}
