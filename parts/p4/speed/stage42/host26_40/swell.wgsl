// The flat source provides only the waterline and wind strength. One
// indexed grid covers the horizon, with sub-metre spacing around the player.
struct SeaV {
    @builtin(position) clip:vec4f,
    @location(0) worldPos:vec3f,
    @location(1) @interpolate(flat) plane:vec2f,
}
@vertex fn sea_vertex(@builtin(vertex_index) n:u32,@location(0) plane:vec4f)->SeaV {
    let q=(vec2f(f32(n%321u),f32(n/321u))-160.)/160.;
    let square=q*q;
    let fourth=square*square;
    let eighth=fourth*fourth;
    let offset=q*(62.4+55.*square+270.*fourth+2230.*eighth*eighth);
    let xy=cam.eye.xy+offset;
    let wave=oceanRoll(xy,cam.now.w,plane.w);
    // Gradually transfer sub-grid motion to the analytic normal offshore.
    let rise=wave.height*(1.-smoothstep(91.,325.,length(offset)));
    let point=vec3f(xy,plane.z+rise);
    let rel=point-cam.eye.xyz;
    let z=dot(rel,cam.f.xyz);
    let pos=vec2f(dot(rel,cam.r.xyz)/cam.r.w,dot(rel,cam.u.xyz)/cam.u.w)
        +cam.now.yz*vec2f(2.,-2.)/vec2f(2560.,1440.)*z;
    return SeaV(vec4f(pos,cam.params[7].w+cam.params[10].w*z,z),point,plane.zw);
}
// Keep the pack's material lookup, lamp shadows, moving objects and one
// specular hardware ray. The far horizon blends into its own local haze.
fn seaMirror(p:vec3f,n:vec3f,bounce:vec3f,rough:f32,horizon:vec3f)->vec3f {
    let side=select(-1.,1.,n.z>=0.);
    let r=normalize(vec3f(bounce.xy,side*max(.012,bounce.z*side)));
    let sky=mix(horizon,room[1030].rgb*vec3f(.28,.64,.78),smoothstep(.012,.71,r.z));
    var query:ray_query;
    rayQueryInitialize(&query,world,RayDesc(1u,3u,.035,112.,p+.062*n,r));
    rayQueryProceed(&query);
    let hit=rayQueryGetCommittedIntersection(&query);
    if(hit.kind==0u){return sky;}
    var reflected=room[1031].rgb*.33;
    if(hit.instance_custom_data==0u && hit.primitive_index<arrayLength(&attr)){
        let a=attr[hit.primitive_index];
        let row=a.w&4095u;
        if(row<u32(room[1036].x)){
            let rect=room[1040u+5u*row+4u];
            if(rect.z>0.){
                let b=hit.barycentrics;
                let uv=unpack2x16float(a.x)*(1.-b.x-b.y)+unpack2x16float(a.y)*b.x+unpack2x16float(a.z)*b.y;
                let lod=clamp(rough+log2(1.+hit.t*.17),.25,2.);
                let dye=textureSampleLevel(atlas,linear,rect.xy+clamp(fract(uv),vec2f(.04),vec2f(.96))*rect.z,i32(rect.w),lod).rgb;
                reflected=dye*dye*(.21+room[1030].rgb);
            }
        }
    }
    return mix(reflected,sky,.075+.925*smoothstep(18.,112.,hit.t));
}
@fragment fn sea_colour(v:SeaV)->@location(0) vec4f {
    let pixel=vec2i(v.clip.xy);
    let z=1./v.clip.w;
    let surface=v.worldPos;
    let p=surface.xy;
    let rel=surface-cam.eye.xyz;
    let dist=length(rel);
    let d=rel/max(.001,dist);
    let old=textureLoad(depth,pixel,0);
    let zBed=cam.params[7].w/max(.0000001,old-cam.params[10].w);
    let column=select(96.,clamp((zBed-z)*abs(d.z)*dist/z,0.,96.),old>0.);
    let time=select(0.,cam.now.w,v.plane.y>0.);
    let foot=z*cam.r.w/(1280.*max(.065,abs(d.z)));
    let power=v.plane.y;
    let roll=oceanRoll(p,time,power);
    var silk=vec3f(0.,0.,.5);
    if(power>0. && foot<1.05){silk=oceanCapillary(p,time,foot,1.63*roll.height+1.25*(roll.wind-.5));}
    let film=tideDetail(p,time,foot)*saturate(power*2.);
    let chop=(roll.slope+film.xy+silk.xy*(.55+.45*power)*(.61+.74*roll.wind)*saturate(power*2.))*(1.-smoothstep(2.5,12.,foot));
    let up=select(-1.,1.,cam.eye.z>surface.z);
    let n=normalize(vec3f(-chop,1.))*up;
    let bounce=reflect(d,n);
    let rim=pow(1.-saturate(-dot(d,n)),5.);
    let mirror=.084+.894*rim;
    let sunset=smoothstep(.72,1.53,room[1032].r/max(.01,room[1032].b));
    let horizon=room[1032].rgb*mix(vec3f(.59,.82,.92),vec3f(.48,.53,.69),sunset);
    let spec=seaMirror(surface,n,bounce,.24+.46*silk.z,horizon);
    let sun=room[1028];
    let shininess=mix(395.,92.,smoothstep(.02,.93,foot));
    let glint=pow(saturate(dot(bounce,sun.xyz)),shininess);
    let light=room[1029].rgb*sun.w;
    let peak=saturate(.5+roll.height*.71);
    let deep=vec3f(.005,.039,.068)*(.63+.62*peak);
    let shallow=vec3f(.02,.21,.205)*(.75+.43*silk.z);
    let clear=exp(-column*.42);
    let sea=mix(deep,shallow,clear)+vec3f(.002,.055,.05)*peak*peak+sunset*vec3f(.014,.028,.007);
    let scatter=sea*(1.+film.b)*(.41+room[1030].rgb+.27*light*saturate(dot(sun.xyz,n)));
// The foaming layer must become transparent at a rock face. The old
    // constant term made a white outline along every contact. A low crest
    // leaves a broken trail behind it and a high one climbs up the strand.
    var gust=vec2f(.5);
    if(foot<4.2 && power>0.){gust=seaGust(p,time);}
    let fan=.58*gust.x+.42*gust.y;
    let atShore=column<2.;
    var cap=0.;
    if(power>0. && foot<1.6){
        cap=crestWake(roll.fronts,gust,roll.rip,foot)*saturate(power*1.4);
    }
    var foam=.0;
    if(atShore || cap>.002){
        var lace=.46;
        if(foot<.31){lace=seaLace(p,time,gust,foot);}
        let wash=.092+power*(.091+.52*peak)*(.38+.81*fan);
        let wet=1.-smoothstep(.026,wash,column);
        let fringe=1.-smoothstep(.014,.093+.076*peak,abs(wash*.72-column));
        let strip=(wet*(.172+.42*lace)+fringe*(.084+.25*lace))*smoothstep(.18,.69,fan+.2*silk.z);
        let spume=cap*(.13+.73*lace)*(.31+.69*gust.y)*(1.-smoothstep(.18,1.6,foot));
        foam=saturate(strip+spume*.81+film.a*(.27*wet+.43*cap));
    }
    let flash=poolFlash(pixel,z,surface,n,-d,sea,1.-mirror);
    let glitter=light*glint*(.48+mirror*1.52)*(.56+.87*gust.y);
    // What lies close under the surface is seen through it, dim: the pipeline adds `glassy` of the picture behind (alpha = -glassy).
    let shine_through=select(0.,exp(-column*.8),up>0. && old>0.);
    let volume=(.81+.19*roll.wind+.16*fan)*scatter*(1.-.8*shine_through);
    let trough=vec3f(.006,.041,.045)*(1.-rim)*roll.breaker;
    let col=mix(volume+trough,spec,mirror)+glitter;
    let froth=(.43*room[1030].rgb+.42*light)*(.72+.38*silk.z);
    let lit=mix(col,froth,foam)+flash;
    let fog=1.-exp(-room[1032].w*max(0.,dist-46.)*.66);

    // Negative alpha is the existing water marker consumed by post.wgsl.
    let glassy=max(.004,.7*shine_through*(1.-mirror)*(1.-foam)*(1.-fog));
    return vec4f(mix(lit,horizon,fog),-glassy);
}
