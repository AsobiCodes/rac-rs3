// The nearest high-alpha surface predicts ONE contact result for this pixel.
// The ordered draw remains authoritative for all fragments and MSAA samples.
struct RxRecord { origin:vec4f, norm:vec4f }
struct RxCache { usable:u32, reserved:u32, spare:vec2u, data:array<RxRecord> }
@group(0) @binding(19) var<storage,read_write> rx:RxCache;
@group(1) @binding(6) var rx_points:texture_2d<f32>;
@group(1) @binding(7) var rx_normals:texture_2d<f32>;
var<private> rx_ordered:bool=false;
struct RxHit { @location(0) p:vec4f, @location(1) g:vec4f }
@fragment @diagnostic(off, derivative_uniformity)
fn rx_cover(i:VOut)->RxHit {
    let n=cross(dpdx(i.w),dpdy(i.w));
    st_prepare(i);
    let c=moby_texel(i);
    let alpha=moby_a(i,c);
    if(i.c.a<0. || alpha<.75 || alpha>=1. || i.style==16u || distance(u.eye.xyz,i.w)>=14.){discard;}
    let v=st_axis(u.eye.xyz-i.w);
    let g=st_geom(n,v);
    return RxHit(vec4f(i.w+g*.003,1.),vec4f(g,1.));
}
@vertex fn rx_screen(@builtin(vertex_index) ix:u32)->@builtin(position) vec4f {
    return vec4f(f32(ix&1u)*4.-1.,f32(ix&2u)*2.-1.,0.,1.);
}
fn rx_index(xy:vec2u)->u32 {return xy.y*2560u+xy.x;}
@fragment fn rx_light(@builtin(position) pos:vec4f)->@location(0) f32 {
    let xy=vec2u(pos.xy);
    if(all(xy==vec2u(0u))){rx.usable=1u;}
    let a=textureLoad(rx_points,vec2i(xy),0);
    let index=rx_index(xy);
    if(a.w==0.){rx.data[index].origin.w=0.;return 0.;}
    let g=textureLoad(rx_normals,vec2i(xy),0).xyz;
    st_pixel=pos.xy;
    let contact=st_close(a.xyz,g,1.);
    rx.data[index]=RxRecord(a,vec4f(g,contact));
    return 0.;
}
fn rx_contact(point:vec3f,g:vec3f,actor:f32)->f32{
    // Actor values above .05 select the same radius, sample count and hit
    // policy in st_close. Keep fixed-coat, reduced-budget and world paths direct.
    let xy=vec2u(st_pixel);
    if(rx_ordered && !ST_FIXED_COAT && coat_contact_class==2u && actor>.05 &&
       xy.x<2560u && xy.y<1440u && rx.usable==1u){
        let hit=rx.data[rx_index(xy)];
        if(all(bitcast<vec4u>(hit.origin)==bitcast<vec4u>(vec4f(point,1.))) &&
           all(bitcast<vec3u>(hit.norm.xyz)==bitcast<vec3u>(g))){
            return hit.norm.w;
        }
    }
    return st_close(point,g,actor);
}
