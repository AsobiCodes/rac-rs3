
// A counter and up to twelve separate radiance records at each 4x4 grid point.
// Identity is independent of batching, clipping, and raster order. No history.
@group(3) @binding(0) var<storage,read_write> optic_store:array<atomic<u32>>;
@group(3) @binding(1) var<storage,read> optic_layers:array<vec4u>;
@group(3) @binding(2) var<uniform> optic_info:vec4u;
const OPTIC_N=12u;
fn optic_index(xy:vec2u)->u32 {return xy.y*optic_info.x+xy.x;}
// Neighbouring taps usually read the same layer. Keep each layer contiguous
// instead of stepping over eleven other records for every adjacent cell.
fn optic_record(cell:u32,k:u32)->u32 {
    let cells=optic_info.x*optic_info.y;
    return ((cells+3u)&~3u)+(k*cells+cell)*4u;
}
fn optic_key(i:VOut)->u32 {
    return optic_info.z*4u+select(0u,1u,i.c.a<0.)+select(0u,2u,i.c.a< -1.5);
}
@fragment @diagnostic(off, derivative_uniformity)
fn fs_optic_source(i:VOut)->@location(0) vec4f {
    var j=i;
    j.pos=vec4f(i.pos.xy*4.,i.pos.zw);
    let gn=cross(dpdx(i.w),dpdy(i.w));
    st_prepare(j);
    st_dx*=.25; st_dy*=.25; st_du*=.25; st_dv*=.25;
    var c=textureSampleGrad(tex, samp, i.uv,st_du,st_dv);
    if(i.c.a>=0. && i.kmx.y>=0.){c=textureSampleLevel(tex, samp, i.uv,gs_level(j));}
    let ra=moby_a(i,c);
    // A material can cross the depth-writing threshold within a pixel.
    // The full-resolution pass still decides the exact colour and Z coverage.
    if(ra<=0. || ra>=1. || (ra>=.75 && optic_info.w==0u)
        || (i.c.a<0. && !moby_tail(i) && moby_alpha(i)==128.)){return vec4f(0.);}
    let cell=optic_index(vec2u(i.pos.xy));
    let k=atomicAdd(&optic_store[cell],1u);
    if(k>=OPTIC_N){return vec4f(0.);}
    let address=optic_record(cell,k);
    var rgb:vec3f;
    if(i.c.a<0.){rgb=moby_rgb(j,c);}
    else{rgb=st_actor(j,c,gn);}
    atomicStore(&optic_store[address],bitcast<u32>(i.pos.w));
    atomicStore(&optic_store[address+1u],optic_key(i));
    atomicStore(&optic_store[address+2u],pack2x16float(rgb.xy));
    atomicStore(&optic_store[address+3u],pack2x16float(vec2f(rgb.z,0.)));
    return vec4f(0.);
}

// Reciprocal clip W is affine on the screen. Project it to the grid point
// before comparing, so a steeply oblique sheet doesn't turn into a miss.
fn optic_tap(p:vec2i,pos:vec4f,slope:vec2f,id:u32)->vec4f {
    let q=clamp(p,vec2i(0),vec2i(optic_info.xy)-1);
    let expected=pos.w+dot(slope,vec2f(q)*4.+2.-pos.xy);
    let cell=optic_index(vec2u(q));
    let count=min(OPTIC_N,optic_layers[cell>>2u][cell&3u]);
    if(count==0u){return vec4f(0.);}
    let limit=max(.000001,abs(expected)*.0004);
    if(count==1u){
        let v=optic_layers[optic_record(cell,0u)>>2u];
        if(v.y!=id || !(abs(bitcast<f32>(v.x)-expected)<limit)){return vec4f(0.);}
        return vec4f(unpack2x16float(v.z),unpack2x16float(v.w).x,1.);
    }
    var best=limit;
    var colour=vec2u(0u);
    // Keep the winning half floats in registers. A hit used to require
    // dependent storage loads after the search, four times per fragment.
    let cells=optic_info.x*optic_info.y;
    let first=optic_record(cell,0u)>>2u;
    for(var k=0u;k<count;k++){
        let rec=optic_layers[first+k*cells];
        let err=abs(bitcast<f32>(rec.x)-expected);
        if(err<best && rec.y==id){colour=rec.zw;best=err;}
    }
    if(best==limit){return vec4f(0.);}
    return vec4f(unpack2x16float(colour.x),unpack2x16float(colour.y).x,1.);
}

@fragment @diagnostic(off, derivative_uniformity)
fn fs_optic_b(i:VOut)->@location(0) vec4f {
    return optic_colour(i,false);
}

@fragment @diagnostic(off, derivative_uniformity)
fn fs_optic_a(i:VOut)->@location(0) vec4f {
    return optic_colour(i,true);
}

@diagnostic(off, derivative_uniformity)
fn optic_colour(i:VOut,high:bool)->vec4f {
    let c=moby_texel(i);
    let ta=floor(c.a*128.+.5);
    let ra=moby_a(i,c);
    let gn=cross(dpdx(i.w),dpdy(i.w));
    let slope=vec2f(dpdx(i.pos.w),dpdy(i.pos.w));
    st_prepare(i);
    let excluded=moby_alpha(i)==128. && (ta>=128. || (i.c.a<0. && !moby_tail(i)));
    if(high){
        if(excluded || ra*128.<96.){discard;}
    }else if(excluded || ra<=0. || ra*128.>=96.){return vec4f(0.);}
    let uv=i.pos.xy*.25-.5;
    let p=vec2i(floor(uv));
    let t=fract(uv);
    let id=optic_key(i);
    let a=mix(optic_tap(p,i.pos,slope,id),optic_tap(p+vec2i(1,0),i.pos,slope,id),t.x);
    let b=mix(optic_tap(p+vec2i(0,1),i.pos,slope,id),optic_tap(p+vec2i(1,1),i.pos,slope,id),t.x);
    let lit=mix(a,b,t.y);
    if(lit.w>.05){return vec4f(lit.rgb/lit.w,ra);}
    if(i.c.a<0.){return vec4f(moby_rgb(i,c),ra);}
    return vec4f(st_actor(i,c,gn),ra);
}
