// The same current-view TLAS and triangle records used by room lighting.
// No extra acceleration build, history or half-resolution reflection image.
@group(1) @binding(13) var<storage, read> liq_room: array<vec4f>;
@group(1) @binding(14) var liq_atlas: texture_2d_array<f32>;
@group(1) @binding(15) var liq_objects: acceleration_structure;
@group(1) @binding(16) var<storage, read> liq_triangle: array<vec4u>;

fn liq_face(word:u32, ray:vec3f)->vec3f {
    let v=vec2f(f32((word>>12u)&1023u),f32(word>>22u))*(2./1023.)-1.;
    let z=1.-abs(v.x)-abs(v.y);
    let xy=select(v,(1.-abs(v.yx))*sign(v),z<0.);
    let n=normalize(vec3f(xy,z));
    return select(n,-n,dot(n,ray)>0.);
}

// Reconstruct the material of a room hit outside the camera image.
// Each atlas tile has a separate mip chain within its rectangle.
fn liq_room_hit(index:u32, b:vec2f, ray:vec3f, travel:f32, rough:f32)->vec3f {
    let sky=liq_room[1030u].rgb;
    let floorLight=liq_room[1031u].rgb;
    if(index>=arrayLength(&liq_triangle)){return floorLight;}
    let tri=liq_triangle[index];
    let row=tri.w&4095u;
    let normal=liq_face(tri.w,ray);
    let key=liq_room[1028u];
    let fill=mix(floorLight,sky,.5+.5*normal.z);
    let diffuse=fill+liq_room[1029u].rgb*(max(0.,dot(normal,key.xyz))*key.w);
    // Special far scenery is geometry without a regular material address.
    let at=1040u+row*5u;
    if(row>=2048u || f32(row)>=liq_room[1036u].x || at+4u>=arrayLength(&liq_room)){return fill;}
    let tile=liq_room[at+4u];
    if(tile.z<=0. || tile.w<0. || tile.w>=f32(textureNumLayers(liq_atlas))){return fill;}
    let uv0=unpack2x16float(tri.x);
    let uv=uv0+(unpack2x16float(tri.y)-uv0)*b.x+(unpack2x16float(tri.z)-uv0)*b.y;
    let pixels=max(1.,tile.z*f32(textureDimensions(liq_atlas,0).x));
    let lod=clamp(rough*5.7+log2(1.+travel*.134),0.,max(0.,log2(pixels)-2.));
    let inset=min(.375,.52*exp2(ceil(lod))/pixels);
    let coord=tile.xy+tile.z*clamp(fract(uv),vec2f(inset),vec2f(1.-inset));
    let texel=textureSampleLevel(liq_atlas,lsamp,coord,i32(tile.w),lod);
    let emit=max(0.,liq_room[at+2u].x)*texel.a;
    return min(vec3f(1.65),to_linear(texel.rgb)*(vec3f(.09+emit)+diffuse));
}

// The near/far sludge crossfade shades both finishes in the same invocation.
// Keep the first, higher-detail normal for the one shared reflection.
var<private> liq_sample:vec4f;
var<private> liq_traced:bool;
var<private> liq_travel:f32;
// The place a ray hit is often not in the picture although it is near: a plant or a pole stands before it, or the thing itself is
// thinner than a calculated pixel. Drawn from the room's table there, the reflection changed its tone in the very shape of the
// plant: upright see-through smears beside every stem, which came and went with each picture. So the picture is asked beside that place,
// to both sides, nearest first, where something stands at the same distance. rgb = its light, a = how sure.
const LIQ_BESIDE:bool=true; // RAC_TUNE water_beside
const LIQ_LUM:vec3f=vec3f(.2126,.7152,.0722);
fn liq_beside(clip:vec3f,eps:f32,wide:f32)->vec4f {
    let steps=array<f32,9>(.0009,.0021,.0045,.0085,.015,.025,.04,.06,.085);
    var sum=vec4f(0.);
    var sure=0.;
    for(var i=0u;i<9u;i++){
        let far=steps[i];
        if(far>wide || sure>1.6){break;}
        for(var side=-1.;side<2.;side+=2.){
            let at=vec2f(clip.x+side*far,clip.y);
            if(at.x<=.002 || at.x>=.998){continue;}
            let room=2.*eps+1.2*far*clip.z;
            let same=1.-smoothstep(.5*room,room,abs(scene_z(at)-clip.z));
            if(same<=0. || wpos_at(vec2i(at*w.size.xy)).a>=.5){continue;}
            let k=same/(far+.004);
            sum+=vec4f(to_linear(textureSampleLevel(scene,lsamp,at,0.).rgb),1.)*k;
            sure+=same*(1.-.75*far/.085);
        }
    }
    return vec4f(sum.rgb/max(sum.a,1.e-5),saturate(sure));
}
fn liq_trace(origin:vec3f,ray:vec3f,rough:f32)->vec4f {
    if(liq_traced){return liq_sample;}
    liq_traced=true;
    var request:ray_query;
    rayQueryInitialize(&request,liq_objects,RayDesc(1u,3u,.008,96.,origin,ray));
    rayQueryProceed(&request);
    let h=rayQueryGetCommittedIntersection(&request);
    if(h.kind==0u){return vec4f(0.);}
    liq_travel=h.t;
    let point=origin+ray*h.t;
    let clip=project(point);
    var screenWeight=0.;
    var visible=vec3f(0.);
    if(on_screen(clip)){
        let eps=clamp(.0045*clip.z,.025,.18)+min(.04,.003*h.t);
        let difference=abs(scene_z(clip.xy)-clip.z);
        let coord=clamp(vec2i(clip.xy*w.size.xy),vec2i(0),vec2i(w.size.xy)-vec2i(1));
        // Never feed back a liquid texel or the silhouette of a nearer wall.
        if(difference<2.*eps && wpos_at(coord).a<.5){
            let border=min(clip.xy,1.-clip.xy);
            screenWeight=smoothstep(.002,.021,min(border.x,border.y))*
                (1.-smoothstep(.55*eps,2.*eps,difference));
            visible=to_linear(textureSampleLevel(scene,lsamp,clip.xy,0.).rgb);
        }
    }
    var radiance=visible;
    if(screenWeight<1.){
        // Moving BLAS primitive indices have no static material row. If a
        // reflected actor is off camera, keep its true silhouette in ambient.
        var indirect=vec3f(.018,.021,.033)+.12*min(vec3f(.45),liq_room[1031u].rgb);
        if(h.instance_custom_data==0u){
            indirect=liq_room_hit(h.primitive_index,h.barycentrics,ray,h.t,rough);
        }
        if(LIQ_BESIDE && on_screen(clip)){
            let still=h.instance_custom_data==0u;
            let eps=clamp(.0045*clip.z,.025,.18)+min(.04,.003*h.t);
            let beside=liq_beside(clip,eps,select(.02,.09,still));
            // The room's own drawing stays in it, at the brightness of what is seen beside.
            let drawn=indirect*clamp(dot(beside.rgb,LIQ_LUM)/max(dot(indirect,LIQ_LUM),.004),.1,4.);
            indirect=mix(indirect,mix(beside.rgb,drawn,select(0.,.4,still)),beside.a);
        }
        radiance=mix(indirect,visible,screenWeight);
    }
    let keep=(1.-smoothstep(54.,96.,h.t))*(1.-rough*.24);
    liq_sample=vec4f(max(radiance,vec3f(0.)),keep);
    return liq_sample;
}

// Retain the native depth march on a miss. Particle quads and some
// transparent covers are present in the raster image without a BLAS.
fn liq_gloss(p:vec3f,r:vec3f,dist:f32,jit:f32,air:vec3f,soft:f32,rough:f32)->vec3f {
    let start=p+vec3f(0.,0.,.02);
    let result=liq_trace(start,r,rough);
    let ambient=env(r,air);
    if(result.w>0.){return mix(ambient,result.rgb,result.w);}
    let hit=reflect_ray(start,r,jit);
    if(hit.w<=0.){return ambient;}
    let blur=(soft+.014*hit.z/(hit.z+dist))*(1.+FAR_BLUR*smoothstep(FAR_FROM,FAR_TO,dist));
    return mix(ambient,soft_scene(hit.xy,blur,jit),hit.w);
}
