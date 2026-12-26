
// World, layer and posed geometry share one compact material buffer.
// The order of raster writes is the visibility decision. Only the depth winner
// reaches the fullscreen lighting stage. The later colour pass still owns MSAA,
// coverage, special charts, atmospheric overrides and ordered transparency.
struct DG {
    @location(0) a:vec4u, @location(1) b:vec4u, @location(2) c:vec4u,
    @builtin(frag_depth) z:f32,
}
struct DGResult {key:vec4u,rgb:vec4f}
@group(0) @binding(19) var<storage,read_write> dg_out:array<DGResult>;
@group(1) @binding(6) var dg0:texture_2d<u32>;
@group(1) @binding(7) var dg1:texture_2d<u32>;
@group(1) @binding(8) var dg2:texture_2d<u32>;
@group(1) @binding(9) var dg_depth:texture_depth_2d;
var<private> dg_surface:DG;
fn dg_pair(x:u32,y:u32)->vec4u{return vec4u(x&65535u,x>>16u,y&65535u,y>>16u);}
fn dg_get(x:vec2u)->u32{return x.x|(x.y<<16u);}
fn dg_sign(n:vec2f)->vec2f{return select(vec2f(-1.),vec2f(1.),n>=vec2f(0.));}
fn dg_oct(n:vec3f)->vec2f{
    let q=n.xy/max(1e-8,dot(abs(n),vec3f(1.)));
    return select(q,(1.-abs(q.yx))*dg_sign(q),n.z<0.);
}
fn dg_unit(q:vec2f)->vec3f{
    let z=1.-abs(q.x)-abs(q.y);
    return normalize(vec3f(q-dg_sign(q)*max(0.,-z),z));
}
fn dg_key(i:VOut,c:vec4f,gn:vec3f,placed:bool)->vec4u{
    let a=bitcast<vec4u>(vec4f(i.uv,gn.xy));
    var h=(a.x*2246822519u)^(a.y*3266489917u)^(a.z*668265263u)^(a.w*374761393u);
    h^=pack4x8unorm(c)*2654435761u+i.metal+select(0u,311u,placed);
    return vec4u(bitcast<u32>((1./i.pos.w)/8192.),at_row(i),i.style,(h^(h>>16u))&1023u);
}
var<private> dg_fingerprint:u32;
fn dg_store(i:VOut,g:vec3f,m:StMat,pigment:f32,mirror:f32){
    let id=at_row(i)+1u;
    let actor=select(select(0u,1u,m.actor>.0),select(2u,3u,m.actor>.90),m.actor>.54);
    let deck=u32(round(clamp(m.deck,0.,1.)*3.));
    let tag=id|(i.style<<12u)|(actor<<18u)|(deck<<20u)|(dg_fingerprint<<22u);
    dg_surface.a=dg_pair(pack4x8snorm(vec4f(dg_oct(g),dg_oct(m.n))),
        pack4x8unorm(vec4f(sqrt(max(m.base,vec3f(0.))*.5),m.rough)));
    dg_surface.b=dg_pair(pack4x8unorm(vec4f(sqrt(max(m.emit,vec3f(0.))*.125),m.ao)),
        pack4x8unorm(vec4f(m.metallic,m.coat,m.fuzz,pigment)));
    dg_surface.c=dg_pair(pack4x8unorm(vec4f(i.c.rgb*.5,mirror*.5)),tag);
}
fn dg_material(vertex:VOut,c:vec4f,gn:vec3f,placed:bool)->vec3f {
    // DG_MATERIAL
}
@fragment fn rx_cover(i:VOut)->DG {
    let gn=cross(dpdx(i.w),dpdy(i.w));
    st_prepare(i);
    var c=world_texel(i);
    if(i.metal==0x80000000u){c=vec4f(c.rgb*(1.+.38*i.l.x),c.a*i.l.y);}
    if(i.c.a>=0. && i.kmx.y>=0.){c=textureSampleLevel(tex, samp, i.uv, gs_level(i));}
    if(c.a<.25 || i.c.a< -2.0005 || !st_active()){discard;}
    if((i.c.a>=0. || moby_tail(i)) && floor(c.a*128.+.5)<128.){discard;}
    if(i.c.a>=0. && i.c.a-floor(i.c.a+.5)>.0005){discard;}
    let placed=i.c.a>=0.;
    dg_surface.z=(1./i.pos.w)/8192.;
    dg_fingerprint=dg_key(i,c,gn,placed).w;
    _ = dg_material(i,c,gn,placed);
    // An unsupported front surface hides the old deferred prediction. It
    // will be shaded by the original pipeline with its own coverage.
    return dg_surface;
}
@vertex fn rx_screen(@builtin(vertex_index) ix:u32)->@builtin(position) vec4f {
    return vec4f(f32(ix&1u)*4.-1.,f32(ix&2u)*2.-1.,0.,1.);
}
fn dg_shade(pos:vec4f,tag:u32,z:f32,cd:vec4f)->vec3f {
    let xy=vec2i(pos.xy);
    let a=textureLoad(dg0,xy,0);
    let b=textureLoad(dg1,xy,0);
    let oct=unpack4x8snorm(dg_get(a.xy));
    let g=dg_unit(oct.xy);
    let n=dg_unit(oct.zw);
    let br=unpack4x8unorm(dg_get(a.zw));
    let ea=unpack4x8unorm(dg_get(b.xy));
    let params=unpack4x8unorm(dg_get(b.zw));
    let uv=pos.xy/vec2f(textureDimensions(dg0));
    let clip=vec2f(uv.x*2.-1.,1.-uv.y*2.);
    let rows=transpose(u.view_proj);
    let x=rows[0].xyz-clip.x*rows[3].xyz;
    let y=rows[1].xyz-clip.y*rows[3].xyz;
    let ray=cross(x,y);
    var i:VOut;
    i.pos=pos;
    i.w=u.eye.xyz+ray*((z*8192.)/dot(rows[3].xyz,ray));
    i.c=vec4f(cd.xyz*2.,1.);
    i.surface_row=(tag&4095u)-1u;
    i.style=(tag>>12u)&63u;
    let v=st_axis(u.eye.xyz-i.w);
    let actors=array<f32,4>(0.,.47,.728,1.);
    var m=StMat(br.xyz*br.xyz*2.,ea.xyz*ea.xyz*8.,n,br.w,params.x,ea.w,params.y,params.z,actors[(tag>>18u)&3u],f32((tag>>20u)&3u)/3.);
    let pigmentMetal=params.w;
    let reflection=cd.w*2.;
    let separation=distance(i.w,u.eye.xyz);
    let ship=at_family()==0u;
    let aux=false;
    let crown=vec4f(0.);
    st_pixel=pos.xy;
    // DG_CACHE
    // DG_LIGHT
}
@fragment fn rx_light(@builtin(position) pos:vec4f)->@location(0) f32 {
    let xy=vec2i(pos.xy);
    let data=textureLoad(dg2,xy,0);
    let tag=dg_get(data.zw);
    var result:DGResult;
    if(tag!=0u){
        let z=textureLoad(dg_depth,xy,0);
        result.key=vec4u(bitcast<u32>(z),(tag&4095u)-1u,(tag>>12u)&63u,tag>>22u);
        result.rgb=vec4f(dg_shade(pos,tag,z,unpack4x8unorm(dg_get(data.xy))),1.);
    }
    dg_out[u32(xy.y)*2560u+u32(xy.x)]=result;
    return 0.;
}
