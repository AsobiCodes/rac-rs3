// The last four layers stay reserved for the common geological response.
// The four before them carry a local profile, metal grain, stone and damage.
fn finishLayer(at:vec2f,layer:i32,mip:f32)->vec4f {
    return textureSampleLevel(atlas,linear,fract(at),i32(textureNumLayers(atlas))-8+layer,clamp(mip,0.,8.));
}
struct Workshop {
    tint:vec3f,
    normal:vec3f,
    rough:f32,
    metal:f32,
    coat:f32,
    shade:f32,
}
fn finishSafe(n:vec3f,v:vec3f)->vec3f{
    return stoneUnit(n+v*max(.0,.053-dot(n,v)));
}
fn floorRelief(uv:vec2f,dx:vec2f,mip:f32)->vec2f {
    if(STONE_STEPS<=0 || dot(dx,dx)<1.e-9){return uv;}
    // March through the engraved profile and interpolate the first crossing.
    let amount=1./f32(max(1,STONE_STEPS));
    var last=-1.;
    var f=1.;
    for(var k=1;k<=STONE_STEPS;k++){
        let now=f32(k)*amount;
        let h=finishLayer(uv+dx*now,0,mip).z+now-1.;
        if(h>=0.){f=now-amount*h/max(.0001,h-last);break;}
        last=h;
    }
    return fract(uv+dx*f);
}
fn handFinish(stage:Workshop,face:vec3f,v:vec3f,x:vec3f,z:f32,
        p:vec2i,d:vec3f,slot:u32,uv:vec2f,lod:f32,role:f32)->Workshop {
    var out=stage;
    let sight=max(.12,dot(face,v));
    let foot=cam.r.w*z/(1280.*sight);
    let far=1.-smoothstep(74.,175.,z);
    // Continuous weather across panel boundaries. Beaded water catches on
    // exposed edges. On sheltered faces vertical mineral trails are longer.
    let right=select(stoneUnit(vec3f(face.y,-face.x,0.)),vec3f(1,0,0),abs(face.z)>.74);
    let up=stoneUnit(cross(face,right));
    let wall=abs(face.z)<.72;
    let planar=select(x.xy,vec2f(dot(x.xy,vec2f(.657,.754)),x.z),wall);
    let q=x.xy*vec2f(.119,.141)+x.z*vec2f(.039,-.126);
    let stain=finishLayer(q,2,log2(max(.01,foot*72.)));
    let grain=finishLayer(planar*vec2f(.893,.716)+.126*q,1,log2(max(.01,foot*437.)));
    let streak=clamp(.65*stain.w+.35*grain.a,0.,1.);
    var carry=1.;
    if(role==81. || role==82. || role==85.){
        let near=role!=85.;
        let hx=textureLoad(gb,p+vec2i(1,0),0);
        let hy=textureLoad(gb,p+vec2i(0,1),0);
        let dx=fract(unpack2x16unorm(hx.x)-uv+.5)-.5;
        let dy=fract(unpack2x16unorm(hy.x)-uv+.5)-.5;
        let valid=((hx.w&4095u)==slot && (hy.w&4095u)==slot) && max(length(dx),length(dy))<.2;
        let inv=1280./max(.0001,cam.r.w*z);
        let a=cam.r.xyz*dx.x-cam.u.xyz*dy.x;
        let b=cam.r.xyz*dx.y-cam.u.xyz*dy.y;
        let A=a-cam.f.xyz*dot(a,d);
        let B=b-cam.f.xyz*dot(b,d);
        let uAxis=(A-face*dot(A,face))*inv;
        let vAxis=(B-face*dot(B,face))*inv;
        let strength=select(.0,1.,valid)*(1.-smoothstep(3.13,5.3,lod+9.));
        let height=select(.033,.048,role==81.)*strength;
        let delta=-height*vec2f(dot(uAxis,v),dot(vAxis,v))/sight;
        let ray=delta/max(1.,length(delta)/.059);
        var at=uv;
        if(near && z<48. && strength>.001){at=floorRelief(uv,ray,lod+8.54);}
        let relief=finishLayer(at,select(3,0,near),lod+8.61);
        let pitch=(relief.xy-.5)*select(2.16,1.31,near)*strength;
        let bump=stoneUnit(uAxis)*pitch.x+stoneUnit(vAxis)*pitch.y;
        out.normal=stoneUnit(mix(stage.normal,face,.77)-bump);
        out.shade=clamp(.51+relief.z*.92,.42,1.11);
        if(near){
            let insert=smoothstep(.04,.98,relief.w);
            let low=smoothstep(.16,.51,relief.z);
            let copper=mix(vec3f(.061,.108,.089),vec3f(.325,.194,.069),smoothstep(.24,.76,streak));
            let patina=select(vec3f(.285,.247,.179),copper,role==81.);
            let inset=1.-smoothstep(.054,.11,length(at-.5));
            let field=mix(stage.tint,patina,insert*.79);
            out.tint=field*(.79+.31*low);
            if(role==81.){out.tint=mix(out.tint,vec3f(.039,.142,.093),inset*.57);}
            out.metal=mix(stage.metal,.79,insert);
            out.coat=mix(stage.coat,.47,max(insert,inset*.74));
            out.rough=mix(stage.rough,.253+.134*streak,max(insert,inset*.78));
        }else{
            out.rough=.72+.176*relief.w;out.coat=.025;
            out.metal=.0;carry=.47;
        }
    }
    if(role==83. || role==82.){
        // Salt speckling, worn high points and hairlines in the coating.
        let wear=smoothstep(.633,.882,streak+.183*(grain.b-.47));
        let exposed=smoothstep(.13,.51,grain.b)*(.64+.36*stain.b);
        let oxide=mix(vec3f(.054,.104,.096),vec3f(.165,.078,.031),stain.w);
        out.tint=mix(out.tint*(.867+.243*exposed),oxide,.36*wear);
        out.metal=clamp(max(out.metal,.35+.21*exposed-.23*wear),0.,.92);
        out.rough=clamp(out.rough*.68+.091+.215*wear,.197,.832);
        out.coat=max(.14,out.coat+.084-.146*wear);
    }
    if(role==84.){
        let rise=1.-smoothstep(.14,.66,abs(face.z));
        let shift=x.z*1.16+.54;
        let mortar=abs(fract(shift)-.5);
        let aa=clamp(foot*.61,.001,.114);
        let edge=1.-smoothstep(.001,.012+aa,mortar);
        let sink=(1.-smoothstep(.012,.065,foot))*rise;
        let fissure=edge*sink;
        let sand=finishLayer(planar*vec2f(.611,.792),2,log2(max(.01,foot*332.)));
        let dirt=smoothstep(.16,.82,1.-stain.w+.14*rise);
        let roll=(sand.xy-.5)*(.35+.29*dirt);
        let lip=sign(fract(shift)-.5)*fissure*.26;
        out.normal=stoneUnit(out.normal-(right*roll.x+up*(roll.y+lip))*far);
        out.tint*=vec3f(1.05,1.02,.985)*(.82+.26*sand.b+.128*stain.w-.09*dirt);
        out.tint=mix(out.tint,out.tint*vec3f(.714,.798,.77),dirt*.69);
        out.rough=clamp(.61+.29*dirt-.13*sand.b,.31,.89);
        out.shade*=1.-.33*fissure;
        carry=.34;
    }
    let trail=(grain.xy-.5)*(.35*carry*far);
    out.normal=finishSafe(stoneUnit(out.normal-right*trail.x-up*trail.y),v);
    out.tint*=.934+.17*streak;
    return out;
}
fn rootTint(pos:vec3f,n:vec3f,dist:f32,contact:f32)->vec4f {
    let q=vec2f(pos.x*.456+pos.y*.761,pos.z*.75+pos.x*.24);
    let sea=finishLayer(q*.47,2,log2(max(.02,.173*dist)));
    let bed=finishLayer(q*2.7,2,log2(max(.02,dist)));
    let mineral=sea.z+.35*bed.z-.68;
    let cover=smoothstep(.12,.77,contact+mineral*1.1);
    let deep=vec3f(.026,.054,.018);
    let light=vec3f(.183,.216,.047);
    let leaf=mix(deep,light,clamp(.54+mineral*2.1+.2*n.z,.0,1.));
    return vec4f(leaf*(.57+.63*bed.z),cover);
}
