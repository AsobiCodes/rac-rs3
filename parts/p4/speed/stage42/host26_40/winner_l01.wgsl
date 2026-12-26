// Studio scene.wgsl, same local rig, receiver bounds and field clock.
fn fixture_axis(a:vec3f)->vec3f{return a*inverseSqrt(max(1.e-22,dot(a,a)));}
const DV_CENTER=vec3f(462.39,814.81,212.);
fn dv_hall(p:vec3f)->f32{
    if(room[1026].w<0. || !dv_map()){return .0;}
    let q=p-DV_CENTER;
    return (1.-smoothstep(41.,57.,length(q.xy)))*smoothstep(-9.,-3.,q.z)*(1.-smoothstep(34.,48.,q.z));
}
fn dv_rig(i:u32,t:f32)->mat3x3f{
    let base=f32(i)*.785398163;
    let signum=select(1.,-1.,(i&1u)!=0u);
    let angle=base+.257436*signum;
    let r=vec3f(cos(angle),sin(angle),.0);
    let s=vec3f(-r.y,r.x,.0);
    let mast=r*29.12+vec3f(.0,.0,8.802);
    let swing=sin(t*.583+base*3.);
    let bow=.35+.077*sin(t*.71-base*2.);
    let forward=normalize(-r+s*(.41*swing)+vec3f(.0,.0,-bow));
    let tone=mix(vec3f(.241,.48,1.26),vec3f(1.05,.293,.074),select(.0,.807,(i&2u)!=0u));
    return mat3x3f(mast,forward,tone);
}
// Gaussian transverse beam integrated over the segment before the depth hit.
// The penumbra widens with distance. Its extinction prevents white fog at eye level.
fn dv_beamway(v:vec3f,d:f32)->vec3f{
    let localEye=eye()-DV_CENTER;
    // Reuse the eight rigs prepared by this workgroup.
    var light=vec3f(.0);
    for(var i=0u;i<8u;i++){
        let rig=l01_rig[i];
        let source=rig[0]-localEye;
        let axis=rig[1];
        let forward=dot(source,-v);
        let cosine=dot(v,axis);
        let k=max(.023,1.-cosine*cosine);
        let u0=dot(-source,axis);
        let dist=(forward-u0*cosine)/k;
        let mid=clamp(dist,.0,d);
        let along=clamp(u0-mid*cosine,.0,34.);
        let width=.327+along*.061;
        let toAxis=-source-v*mid-axis*along;
        let s=dot(toAxis,toAxis)/(width*width);
        let toLamp=-source-v*min(d,max(.0,forward));
        let halo=dot(toLamp,toLamp);
        let glare=exp(-.287*halo)*.098+exp(-1.85*halo)*.476;
        light+=rig[2]*glare*smoothstep(-.4,.74,d-forward);
        if(s<4.4){
            let view=smoothstep(.0,.74,d)*(.58+.42*abs(cosine));
            let envelope=(1.-smoothstep(17.,33.,along))*smoothstep(-.2,.84,along);
            let f=exp(-1.162*s)*view*envelope;
            light+=rig[2]*(f*.166/(sqrt(k)*(.886+along*.114)));
        }
    }
    return light;
}
fn dv_sweep(q:vec3f,n:vec3f,v:vec3f,col:vec3f,rough:f32)->vec3f {
    var radiance=vec3f(.0);
    // Every invocation in this dispatch sees the same field clock.
    for(var i=0u;i<8u;i++){
        let rig=l01_rig[i];
        let ray=q-rig[0];
        let axial=max(.0,dot(ray,rig[1]));
        let lateral=ray-rig[1]*axial;
        let width=.399+.099*axial;
        let dist=dot(lateral,lateral)/(width*width);
        if(dist>5.47 || axial<.01 || axial>34.){continue;}
        let l=-fixture_axis(ray);
        let key=max(.0,dot(n,l));
        if(key<.01){continue;}
        let spread=sqrt(width);
        let lens=pow(max(.0,dot(n,fixture_axis(l+v))),mix(132.,18.,rough));
        let wash=exp(-.967*dist)*(.97-.61*smoothstep(8.,32.,axial));
        var hit:ray_query;
        rayQueryInitialize(&hit,world,RayDesc(5u,3u,.003,max(.004,length(ray)-.45),q+DV_CENTER+n*.014,l));
        rayQueryProceed(&hit);
        let vis=select(.0,1.,rayQueryGetCommittedIntersection(&hit).kind==0u);
        radiance+=rig[2]*wash*vis*(col*key*1.43+lens*.68)/spread;
    }
    return radiance;
}
fn dv_illumination(p:vec3f,n:vec3f,v:vec3f,col:vec3f,rough:f32,ao:f32,inputLight:vec3f,actor:bool)->vec3f {
    let raw=inputLight+l01_pulse(p,v,actor);
    let hall=dv_hall(p);
    if(hall<=.001){return raw;}
    let q=p-DV_CENTER;
    let dist=length(q.xy);
    let radial=vec3f(q.xy/max(.01,dist),.0);
    let rim=pow(1.-clamp(dot(n,v),.0,1.),2.67);
    let bounce=smoothstep(14.,26.,dist)*(1.-smoothstep(30.,38.,dist))*(1.-smoothstep(-2.,12.,q.z));
    let flare=pow(max(.0,dot(reflect(-v,n),fixture_axis(radial*sign(27.5-dist)-vec3f(.0,.0,.61)))),10.);
    let lava=vec3f(1.51,.241,.037)*bounce*(.433*col*(1.-.821*n.z)+.094*flare);
    let ceiling=smoothstep(.5,11.,q.z);
    let cool=vec3f(.077,.116,.382)*(.312+.763*ceiling);
    let blue=vec3f(.135,.371,.762);
    let shine=reflect(-v,n);
    let lightLine=pow(max(.0,1.-abs(shine.z-.267)),mix(62.,12.,rough));
    let farSide=pow(max(.0,.5+.5*dot(shine.xy,radial.xy)),3.);
    let sheen=blue*(.043+.129*farSide)*lightLine*(1.-.52*rough);
    let backRim=(cool+.338*blue)*rim*(.064+.311*smoothstep(-.12,.88,n.z));
    let result=raw*mix(vec3f(.716,.783,.912),vec3f(.407,.437,.625),ceiling);
    let diffuse=(cool*.292+blue*max(.0,-n.y)*.076)*col;
    var beams=vec3f(.0);
    if(q.z<9.3 && dist<30.){beams=dv_sweep(q,n,v,col,rough);}
    return mix(raw,result+ao*(lava+backRim+diffuse+sheen+beams),hall);
}

fn dv_map()->bool {
    let code=room[1038];
    return all(code.yzw==vec3f(234.,1.,88.)) && (code.x==7. || code.x<0.);
}
fn sc_veil(q:vec3f,v:vec3f,far:f32,reach:f32,radius:f32)->f32{
    let proj=dot(q,v);
    if(proj<=-.078 || proj>=far){return 0.;}
    let d=q-v*proj;
    let r=.202*reach+.68*radius;
    let sq=dot(d,d)/(r*r);
    if(sq>8.5){return 0.;}
    let path=clamp(min(far-proj,proj+.18)/max(r,.02),.0,1.);
    let shape=exp2(-sq*2.16)+.34*exp2(-sq*.628);
    return shape*mix(.36,1.,path)*smoothstep(-.078,.12,proj);
}


// The entry points have 8 x 8 threads. All lanes reach this before depth rejection.
var<workgroup> l01_rig:array<mat3x3f,8>;
fn l01_prepare(id:vec3u) {
    if((id.y&7u)==0u){
        let i=id.x&7u;
        l01_rig[i]=dv_rig(i,cam.now.w);
    }
    workgroupBarrier();
}

// Exact Studio prefix, including its true patch radii. Scatter is emission,
// before exposure, the local fixture wash and the air-to-surface blend.
fn l01_pulse(p:vec3f,v:vec3f,actor:bool)->vec3f {
    let count=u32(cam.l01[0].x);
    if(count==0u){return vec3f(0.);}
    let d=distance(eye(),p);
    var fog=vec3f(0.);
    for(var k=0u;k<count;k++){
        let at=1u+3u*k;
        let sphere=cam.l01[at];
        let energy=cam.l01[at+1u];
        let shape=cam.l01[at+2u];
        let q=sphere.xyz-p;
        let axis=shape.xyz;
        let av=dot(axis,v);
        let ta=clamp((av*dot(q,v)-dot(q,axis))/max(.0001,dot(axis,axis)-av*av),-1.,1.);
        let haze=sc_veil(q+axis*ta,v,d,sphere.w,shape.w);
        let pulse=energy.w/(.06+sphere.w*sphere.w);
        fog+=energy.rgb*(.65+.35*energy.rgb)*haze*min(.18,pulse*.742);
    }
    let shell=select(1.,1.-.674*(1.-smoothstep(2.4,8.35,d)),actor);
    let scale=select(room[1035].w*room[1030].w,1.,actor);
    return scale*shell*fog/(1.+2.86*max(fog.x,max(fog.y,fog.z)));
}
