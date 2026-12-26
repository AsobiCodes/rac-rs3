// Four tileable layers per site. Geometry, mineral pigment and the grazing
// trace share a position in metres, including joins across distinct objects.
struct RockFinish { n:vec3f, color:vec3f, cavity:f32, rough:f32, sun:f32 }
fn stoneUnit(x:vec3f)->vec3f{return x*inverseSqrt(max(1.e-12,dot(x,x)));}
fn stoneMap(uv:vec2f,layer:i32,lod:f32)->vec4f{
    return textureSampleLevel(atlas,linear,fract(uv),i32(textureNumLayers(atlas))-4+layer,lod);
}
fn stoneHeight(q:vec3f,w:vec3f,lod:f32)->f32{
    var h=0.;
    if(w.x>.005){h+=stoneMap(q.yz,0,lod).z*w.x;}
    if(w.y>.005){h+=stoneMap(q.xz,0,lod).z*w.y;}
    if(w.z>.005){h+=stoneMap(q.xy,3,lod).z*w.z;}
    return h;
}
fn stoneRelief(q:vec3f,w:vec3f,n:vec3f,v:vec3f,lod:f32,amount:f32)->vec3f{
    let facing=clamp(dot(n,v),.0,1.);
    let dir=(n*facing-v)*(.039*amount/max(.31,facing));
    // Begin slightly above the mean plane. Bound the number of taps and
    // interpolate the bracketing samples instead of snapping to a layer.
    var lo=.0;
    var dh=-1.;
    var t=0.;
    let start=q-dir*.39;
    for(var i=1;i<=STONE_STEPS;i++){
        let step=f32(i)/f32(STONE_STEPS);
        let y=step+stoneHeight(start+step*dir,w,lod)-1.;
        if(y>=0.){
            t=mix(lo,step,clamp(-dh/(y-dh+.00001),.0,1.));
            break;
        }
        lo=step;dh=y;
    }
    return start+t*dir;
}
fn rockFace(p:vec3f,surface:vec3f,v:vec3f,dist:f32,sun:vec3f)->RockFinish{
    let n=stoneUnit(surface);
    let dotV=max(.19,dot(n,v));
    let w2=n*n;
    let weights=w2*w2;
    let w=weights/(weights.x+weights.y+weights.z);
    // Stagger the sediment bands across neighbouring fault planes. Horizontal
    // beds stay coherent around a corner, unlike an independent per-face UV.
    let scale=.1013;
    let q0=scale*p;
    let lod=clamp(log2(max(.01,.0215*dist/dotV)),.0,6.65);
    let broad=stoneMap(q0.xz*.19+q0.y*vec2f(.123,.041),3,max(.0,lod-2.2));
    let slip=stoneMap(q0.yz*.163+q0.x*vec2f(-.098,.013),0,max(.0,lod-2.3));
    let fold=(broad.z-.5)*.51+(slip.z-.5)*.63;
    let q1=q0+vec3f(fold*.112,fold*.097,fold*.038+dot(q0.xy,vec2f(.052,-.034)));
    let close=(1.-smoothstep(8.,34.,dist))*smoothstep(.06,.38,dot(n,v));
    var q=q1;
    if(STONE_STEPS>0 && close>.02){q=stoneRelief(q1,w,n,v,lod,close);}
    let ax=stoneMap(q.yz,0,lod);
    let ay=stoneMap(q.xz,0,lod);
    let az=stoneMap(q.xy,3,lod);
    let bed=ax*w.x+ay*w.y+az*w.z;
    let oxide=stoneMap(q.yz,1,lod)*w.x+stoneMap(q.xz,1,lod)*w.y+
              stoneMap(q.xy+vec2f(.31,.53),1,lod+1.23)*w.z;
    var slope=(vec3f(.5,ax.xy)*w.x+vec3f(ay.x,.5,ay.y)*w.y+vec3f(az.xy,.5)*w.z-.5)*3.11;
    let micro=1.-smoothstep(21.,91.,dist);
    var grain=.0;
    var pores=1.;
    if(micro>.01 && STONE_STEPS>=2){
        let t=q*6.87+vec3f(.82,.14,.56);
        let detail=clamp(log2(max(.01,.189*dist/dotV)),.0,6.);
        let u=stoneMap(t.yz,2,detail);
        let r=stoneMap(t.xz,2,detail);
        let z=stoneMap(t.xy,2,detail);
        let f=u*w.x+r*w.y+z*w.z;
        let grit=vec3f(.5,u.xy)*w.x+vec3f(r.x,.5,r.y)*w.y+vec3f(z.xy,.5)*w.z;
        slope+=(grit-.5)*(2.43*micro);
        grain=(f.z-.5)*micro;
        pores=mix(1.,f.a,.57*micro);
    }
    // Project the summed gradients into the tangent plane once. This keeps
    // world-aligned bedding continuous across inside corners and overhangs.
    let grad=slope-n*dot(n,slope);
    let perturbed=stoneUnit(n-grad*min(1.02,1.32/max(.01,length(grad))));
    let result=stoneUnit(perturbed+v*max(.0,.086-dot(perturbed,v)));
    let age=vec3f(1.)+vec3f(.34,.21,.067)*fold;
    let poreTint=1.+.41*grain+.48*(bed.z-.505)+.22*fold;
    let pigment=mix(oxide.rgb*2.,vec3f(1.),.24*w.z)*age*poreTint;
    let ao=clamp(pores*(.205+bed.a*.877)*(.91+.15*slip.a),.22,1.);
    var lit=1.;
    if(STONE_STEPS>4 && close>.01 && dot(n,sun)>.0){
        let sv=dot(n,sun);
        let delta=(sun-n*sv)*.023;
        let h1=stoneHeight(q+delta,w,lod+.12)-bed.z-sv*.43;
        let h2=stoneHeight(q+delta*2.35,w,lod+.67)-bed.z-sv*.99;
        lit=1.-.78*close*smoothstep(.04,.31,max(h1,h2));
    }
    return RockFinish(result,clamp(pigment,vec3f(.28),vec3f(1.92)),ao,
        clamp(oxide.w-.15*(bed.z-.5)+.27*(1.-pores),.26,.98),lit);
}
