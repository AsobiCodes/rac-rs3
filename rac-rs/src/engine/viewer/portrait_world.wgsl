// One instance is a four-point lock. Adjacent spans share the same two
// vertices at each knot, including the tangent used for its tapered width.
struct Joint { x:vec4f, y:vec4f, z:vec4f }
struct Frame {
    vp:mat4x4f,
    eye:vec4f,
    sun:vec4f,
    ambient:vec4f,
    info:vec4f, // first tail instance, rigid joint, sRGB target, reserved
    joints:array<Joint,256>,
}
struct Skin { ids:vec4f, weights:vec4f }
@group(0) @binding(0) var<uniform> frame:Frame;
@group(0) @binding(1) var<storage,read> tail:array<Skin>;

fn bone(i:u32)->Joint {
    let first=u32(frame.info.x);
    if(i<first){return frame.joints[u32(frame.info.y)];}
    let skin=tail[i-first];
    let ids=vec3u(skin.ids.xyz);
    let a=frame.joints[ids.x];
    let b=frame.joints[ids.y];
    let c=frame.joints[ids.z];
    let w=skin.weights;
    return Joint(a.x*w.x+b.x*w.y+c.x*w.z,
                 a.y*w.x+b.y*w.y+c.y*w.z,
                 a.z*w.x+b.z*w.y+c.z*w.z);
}
fn rotate(m:Joint,d:vec3f)->vec3f {
    return vec3f(dot(m.x.xyz,d),dot(m.y.xyz,d),dot(m.z.xyz,d));
}
fn unit(d:vec3f)->vec3f {return d*inverseSqrt(max(1.e-20,dot(d,d)));}

// Same z reconstruction as world_clip and Winner's regular-depth merge.
fn world_clip(m:mat4x4f,p:vec3f)->vec4f {
    var c=m*vec4f(p,1.);
    let wr=vec4f(m[0][3],m[1][3],m[2][3],m[3][3]);
    let zr=vec4f(m[0][2],m[1][2],m[2][2],m[3][2]);
    let ww=dot(wr.xyz,wr.xyz);
    if(ww>1.e-6){
        let a=dot(zr.xyz,wr.xyz)/ww;
        let d=zr.xyz-a*wr.xyz;
        if(dot(d,d)<=1.e-10*ww){c.z=a*c.w+(zr.w-a*wr.w);}
    }
    return c;
}
struct Ribbon {
    @builtin(position) clip:vec4f,
    @location(0) light:vec3f,
    @location(1) side:f32,
}
@vertex fn vs_hair(@builtin(instance_index) i:u32,@builtin(vertex_index) v:u32,
    @location(0) a:vec4f,@location(1) b:vec4f,@location(2) c:vec4f,@location(3) d:vec4f,
    @location(4) dye:vec4f,@location(5) normal:vec4f)->Ribbon {
    let k=v/2u;
    let side=f32(v&1u)*2.-1.;
    let knot=select(select(a.xyz,b.xyz,k==1u),select(c.xyz,d.xyz,k==3u),k>=2u);
    let prev=select(select(a.xyz,b.xyz,k==2u),c.xyz,k==3u);
    let next=select(select(b.xyz,c.xyz,k==1u),d.xyz,k>=2u);
    let m=bone(i);
    let p=rotate(m,knot)+vec3f(m.x.w,m.y.w,m.z.w);
    let t=unit(rotate(m,next-prev));
    let n=unit(rotate(m,normal.xyz));
    let eye=unit(frame.eye.xyz-p);
    let axis=cross(t,eye);
    let across=unit(select(cross(t,n),axis,dot(axis,axis)>1.e-8));
    let radius=a.w*length(m.x.xyz)*vec4f(1.,.90,.57,.047)[k];
    let clip=world_clip(frame.vp,p+across*(radius*side));

    // Level key, or a soft overhead key in rooms without directional shadows.
    let key=unit(select(vec3f(-.46,.31,.83),-frame.sun.xyz,frame.sun.w>0.));
    let wrap=clamp(.34+.66*dot(n,key),0.,1.);
    let sky=clamp(n.z*.5+.5,0.,1.);
    let ambient=clamp(frame.ambient.rgb,vec3f(.15),vec3f(.95));
    let fill=vec3f(.20+.18*sky)+.28*ambient;
    let tip=f32(k)/3.;
    let halfDir=unit(eye+key);
    let stripe=max(0.,1.-pow(abs(dot(t,halfDir)),2.));
    let sheen=stripe*stripe*stripe*stripe*wrap*tip;
    let rim=1.-clamp(abs(dot(n,eye)),0.,1.);
    let gloss=select(.13,.045,c.w==6.);
    let light=dye.rgb*((fill+.76*wrap)*mix(.69,1.08,tip)+.25*rim*rim)
              +vec3f(.99,.88,.72)*gloss*sheen;
    return Ribbon(clip,light,side);
}

// Use the same highlight shoulder and target encoding as Winner present.
@fragment fn fs_hair(v:Ribbon)->@location(0) vec4f {
    let x=max(v.light*(1.-.18*v.side*v.side),vec3f(0.));
    let compressed=min(x,vec3f(.316))+.684*(1.-exp(-max(x-.316,vec3f(0.))/.684));
    let peak=max(.001,max(x.x,max(x.y,x.z)));
    let desat=compressed*(.88+.12*x/peak);
    var c=pow(mix(compressed,desat,smoothstep(.35,2.4,peak)),vec3f(1./2.2));
    if(frame.info.z>0.){c=select(c/12.92,pow((c+.055)/1.055,vec3f(2.4)),c>vec3f(.04045));}
    return vec4f(c,1.);
}
