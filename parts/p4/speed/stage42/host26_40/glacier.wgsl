// Polished ice with compressed fractures below the surface. The two optical
// layers shift at distinct depths. This stays solid in the camera depth and
// occlusion buffers, including at the join between a shelf and a terrain strip.
struct Glacier {
    n:vec3f,
    body:vec3f,
    rough:f32,
    frost:f32,
    milk:f32,
    glass:f32,
    speck:f32,
}
fn iceSample(q:vec3f,w:vec3f,k:i32,lod:f32)->vec4f{
    return stoneMap(q.yz,k,lod)*w.x+stoneMap(q.xz,k,lod)*w.y+stoneMap(q.xy,k,lod)*w.z;
}
fn iceSlope(x:vec4f,y:vec4f,z:vec4f,w:vec3f)->vec3f{
    return vec3f(.5,x.xy)*w.x+vec3f(y.x,.5,y.y)*w.y+vec3f(z.xy,.5)*w.z-vec3f(.5);
}
fn glacierFace(p:vec3f,face:vec3f,v:vec3f,dist:f32)->Glacier{
    let n=stoneUnit(face);
    let dotV=max(.17,dot(n,v));
    let w2=n*n;
    let weights=w2*w2;
    let w=weights/max(.0001,weights.x+weights.y+weights.z);
    let close=1.-smoothstep(14.,55.,dist);
    let lod=clamp(log2(max(.01,.031*dist/dotV)),.0,6.6);
    let m=p*.1098;
    let pan=stoneMap(m.yz*.321+m.x*vec2f(-.19,.023),3,max(.0,lod-1.6));
    let fold=stoneMap(m.xz*.305+m.y*vec2f(.071,-.059),0,max(.0,lod-1.6));
    let drift=.57*(pan.z-.5)+.46*(fold.z-.5);
    let field=m+vec3f(.127*drift,.194*drift,.093*drift+dot(m.xy,vec2f(.215,-.129)));
    var q=field;
    if(STONE_STEPS>0 && close>.02){
        q=stoneRelief(field,w,n,v,lod,.51*close*smoothstep(.04,.31,dotV));
    }
    let sx=stoneMap(q.yz,0,lod);
    let sy=stoneMap(q.xz,0,lod);
    let sz=stoneMap(q.xy,3,lod);
    let height=sx*w.x+sy*w.y+sz*w.z;
    let slope=iceSlope(sx,sy,sz,w);
    let flow=vec3f(fold.x-.5,pan.x-.5,fold.y+pan.y-1.);
    let plane=slope*3.86+flow*1.44;
    let polished=stoneUnit(n-(plane-dot(plane,n)*n));
    let look=stoneUnit(refract(-v,polished,.76336));
    // At grazing angles a denser pressure band lies beneath the thin white
    // crack at the top. The deeper traces keep moving after the surface
    // height march fades out. View parallax has no dependency on game time.
    let bend=look-polished*dot(look,polished);
    let inner=q+look*(.008+.017*height.z)+bend*.013;
    let veil=iceSample(inner,w,1,lod);
    let depth=q*.546+look*(.096+.082*pan.z)+vec3f(.463,.113,.287);
    let buried=iceSample(depth,w,1,lod+.34);
    let milky=clamp(.24*veil.b+.34*buried.b+.34*pan.w+.39*drift,.0,1.);
    let closeGrain=1.-smoothstep(20.,88.,dist);
    var scuff=.46;
    var bubbles=.0;
    var ripple=vec3f(.0);
    if(STONE_STEPS>0 && closeGrain>.01){
        let t=field*7.31+vec3f(.03,.41,.19);
        let detail=clamp(log2(max(.01,.198*dist/dotV)),.0,6.55);
        let dx=stoneMap(t.yz,2,detail);
        let dy=stoneMap(t.xz,2,detail);
        let dz=stoneMap(t.xy,2,detail);
        let fines=dx*w.x+dy*w.y+dz*w.z;
        scuff=mix(.46,fines.a,closeGrain);
        bubbles=fines.z*closeGrain;
        ripple=iceSlope(dx,dy,dz,w)*closeGrain;
    }
    // Paired crevasse edges terminate at changes in stress. Evaluate the
    // parting in world coordinates so it can turn across large planar seams.
    let axis=dot(p+.41*look,vec3f(.723,-.517,1.08));
    let tear=sin(axis+2.03*drift+.99*height.z+.39*veil.b+.079*scuff);
    let breadth=.011+min(.079,dist*.00153/dotV);
    let split=smoothstep(.28,.65,buried.b+.37*fold.z-.33+.26*pan.z);
    let sharp=split*(1.-smoothstep(.001,breadth,abs(tear)))*closeGrain;
    let roll=split*(1.-smoothstep(.001,breadth*1.71,abs(tear-breadth*1.44)))*closeGrain;
    let frost=smoothstep(.41,1.1,.46*veil.a+.17*buried.a+.16*scuff+.54*max(n.z,0.)+.19*drift);
    let fractures=1.09*veil.r+.52*buried.r+.71*roll;
    let crack=saturate(1.34*veil.g+.49*buried.g+.88*sharp);
    let polishedDepth=saturate(.62+.52*height.z-.31*crack-.19*frost);
    let rough=clamp(.128+.151*scuff+.286*frost+.083*veil.g+.043*milky,.113,.58);
    let grad=ripple*(3.28+scuff*1.46)+slope*.39;
    let finish=stoneUnit(polished-(grad-polished*dot(grad,polished)));
    let result=stoneUnit(finish+v*max(.0,.053-dot(finish,v)));
    // A longer optical path filters the reds first. Opaque mineral inclusions
    // and bubble trails scatter the key back toward white.
    let path=max(.15,1.43-.87*milky-.41*height.z+.71*crack+.33*drift);
    let trans=exp(-vec3f(2.04,1.31,1.09)*path);
    let core=vec3f(.005,.009,.012)+vec3f(.138,.171,.188)*trans;
    let bands=vec3f(.167,.202,.228)*saturate(.86*fractures+.63*bubbles+.17*milky);
    let dust=vec3f(.212,.267,.315)*(.73+.24*scuff+.26*height.z);
    var pigment=mix(core+bands,dust,frost*.68);
    pigment*=mix(1.,.11,crack)*(.51+.76*height.z+.18*drift);
    return Glacier(result,pigment,rough,frost,milky,polishedDepth,bubbles+.21*fractures);
}

fn glacierLight(n:vec3f,v:vec3f,body:vec3f,film:vec4f,rough:f32,ao:f32,
                sky:vec3f,local:vec3f,solar:vec3f,high:vec3f,bake:vec3f)->vec3f{
    let r=reflect(-v,n);
    let up=smoothstep(-.31,.91,n.z);
    let sheen=saturate(dot(n,v));
    let frost=film.x;
    let energy=dot(sky,vec3f(.25,.65,.1));
    let baseLight=mix(vec3f(energy),sky,.42);
    let bounce=.29+.88*baseLight;
    let sun=room[1028];
    let direct=solar*(.16+.74*saturate(dot(sun.xyz,n)));
    let under=room[1030].rgb*(.014+.119*film.y)*(.59+.41*up);
    let cloud=mix(.78,1.15,film.y)*(.92+.08*saturate(bake.g));
    let bodyLight=(bounce+direct+local*.82)*body*cloud*ao;
    // The blurred horizon and crisp, fractured reflections share the
    // view-space normal. The sharp lobe is traced by the regular gloss pass.
    let grazing=pow(1.-sheen,4.);
    let rim=(.038+.36*grazing)*(.31+.69*film.z);
    let edge=mix(room[1031].rgb,room[1030].rgb,smoothstep(-.37,.57,r.z));
    let face=normalize(vec3f(sun.xy,.64));
    let shine=pow(saturate(dot(r,face)),mix(66.,13.,rough));
    let grain=pow(saturate(dot(r,sun.xyz)),mix(227.,48.,rough));
    let split=film.w*(.21+.53*shine+grazing*.48);
    let stripe=pow(saturate(1.-abs(r.z-.38+.19*r.x)),18.);
    let skySheen=(rim*edge+.36*shine*edge+.34*solar*grain+.138*stripe*edge)*(.26+.74*film.z)*(1.-.56*frost);
    let depthGlow=(under+skySheen)*(.39+.61*ao);
    let clarity=vec3f(.79,.895,1.)*split;
    let lightIce=(bodyLight+depthGlow+clarity*ao+.55*min(vec3f(1.35),high))*room[1030].w;
    return mix(lightIce,vec3f(dot(lightIce,vec3f(.25,.68,.07))),.163);
}
