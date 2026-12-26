// 10 aperture, 11 blade edge, 12 wet inoculant. Only the throat occludes the scene.
fn wfx_detail(i: VOut, pixel: f32) -> FxOut {
    let uv = 2.0*i.uv - vec2f(1.0);
    let time = wu.t.x;
    let seed = i.fb.x;
    let aa = clamp(pixel,0.008,0.22);
    var rgb = vec3f(0.0);
    var cover = 0.0;
    if i.k.z == 10.0 {
        let q = vec2f(0.885*uv.x-0.465*uv.y, (0.465*uv.x+0.885*uv.y)*1.84);
        let a = atan2(q.y,q.x+0.00001);
        let r = length(q);
        let curl = a + seed - time*3.1 + r*6.2;
        let wind = 0.021*sin(5.0*curl)+0.014*cos(9.0*curl+time*8.0);
        let rim = r-0.525+wind;
        let warp = rim/(0.023+aa);
        let light = exp2(-warp*warp)*0.023/(0.023+aa);
        let gas = 0.52+0.31*cos(3.0*curl)+0.17*cos(7.0*curl-time*5.0);
        let coils = 0.5+0.5*sin(3.0*curl+rim*38.0+wind*17.0);
        let haze = exp2(-abs(rim)*6.7)*(gas+coils*0.36)*smoothstep(-0.15,0.0,rim);
        let dust = pow(max(0.0,cos(19.0*curl+sin(7.0*curl))),12.0)*exp2(-abs(rim-0.17)*14.0);
        rgb = vec3f(1.89,1.12,3.8)*light+vec3f(0.89,0.07,2.52)*haze+vec3f(1.3,0.29,1.68)*dust;
        cover = 0.98*(1.0-smoothstep(-aa,aa,rim));
    } else if i.k.z == 11.0 {
        let q = vec2f(uv.x,uv.y*3.4);
        let r = length(q);
        let a = atan2(q.y,q.x+0.00001)-time*17.0+seed;
        let edge = abs(r-0.68-0.027*sin(11.0*a));
        let hot = exp2(-edge/(0.05+aa))*0.05/(0.05+aa);
        let flare = 0.56+0.44*cos(3.0*a);
        rgb = vec3f(3.9,1.53,0.23)*hot*(0.6+flare)+vec3f(1.58,0.14,0.008)*exp2(-edge*5.2);
    } else {
        let a = atan2(uv.y,uv.x+0.00001);
        let r = length(uv)+0.065*sin(4.0*a+time*14.0+seed)+0.038*cos(7.0*a-time*8.0);
        let drop = 1.0-smoothstep(0.52-aa,0.56+aa,r);
        let glint = exp2(-length(uv+vec2f(0.21,0.25))*14.0);
        rgb = vec3f(0.57,1.23,0.025)*(0.47*drop+exp2(-abs(r-0.54)*11.0))+vec3f(2.2,2.8,0.86)*glint;
        cover = 0.68*drop;
    }
    let fade = soft_fade(i.pos,0.065)*(1.0-smoothstep(0.88,1.0,length(uv)));
    return FxOut(vec4f(rgb*fade,cover*fade),vec4f(rgb*(fade*0.68*wu.t.z*soft.p.w),0.0));
}
