// Raw full-precision inputs. Visibility is a prediction, never authority over
// the colour pass. At MSAA edges, seams and displaced points the forward
// shader re-traces whenever the prediction differs, including signed zeros.
struct RxRecord { p:vec4f, g:vec4f, light:vec4f };
@group(0) @binding(19) var<storage,read_write> rx_records:array<RxRecord>;
@group(1) @binding(6) var rx_points:texture_2d<f32>;
@group(1) @binding(7) var rx_normals:texture_2d<f32>;
struct RxHit { @location(0) p:vec4f, @location(1) g:vec4f };
@fragment fn rx_cover(i:VOut)->RxHit {
    let n=cross(dpdx(i.w),dpdy(i.w));
    st_prepare(i);
    var c=world_texel(i);
    if(i.metal==0x80000000u){c.a*=i.l.y;}
    if(i.c.a>=0. && i.kmx.y>=0.){c=textureSampleLevel(tex, samp, i.uv, gs_level(i));}
    if(c.a<.25 || i.c.a< -2.0005){discard;}
    if(i.c.a>=0. && (floor(c.a*128.+.5)<128. || i.c.a-floor(i.c.a+.5)>.0005)){discard;}
    let v=st_axis(u.eye.xyz-i.w);
    let g=st_geom(n,v);
    let a=select(0.,1.,i.c.a>=0.);
    return RxHit(vec4f(i.w,a),vec4f(g,1.+f32(at_row(i))));
}
@vertex fn rx_screen(@builtin(vertex_index) ix:u32)->@builtin(position) vec4f {
    return vec4f(f32(ix&1u)*4.-1.,f32(ix&2u)*2.-1.,0.,1.);
}
fn rx_index(xy:vec2u)->u32 {return xy.y*2560u+xy.x;}
@fragment fn rx_light(@builtin(position) pos:vec4f)->@location(0) f32 {
    let xy=vec2u(pos.xy);
    let a=textureLoad(rx_points,vec2i(xy),0);
    let b=textureLoad(rx_normals,vec2i(xy),0);
    var light=vec4f(-1.);
    st_pixel=pos.xy;
    if(b.w>0.){
        let near=distance(u.eye.xyz,a.xyz);
        if(near<select(14.,13.,at_family()==0u)){
            light.x=st_close(a.xyz+b.xyz*select(.008,.003,a.w>.0),b.xyz,a.w);
        }
        if(at_family()==1u && st_data[1028].w>=.01 && near<=161.){
            let l=st_data[1028].xyz;
            let g=select(b.xyz,-b.xyz,dot(b.xyz,l)<0.);
            light.y=at_sun(a.xyz,l,g,a.w,u32(b.w-1.));
        }
    }
    rx_records[rx_index(xy)]=RxRecord(a,b,light);
    return 0.;
}
fn rx_read(p:vec3f,g:vec3f,actor:f32,row:u32,aux:bool)->vec2f {
    let xy=vec2u(st_pixel);
    if(aux || xy.x>=2560u || xy.y>=1440u){return vec2f(-1.);}
    let r=rx_records[rx_index(xy)];
    if(r.g.w<1. || any(bitcast<vec4u>(r.p)!=bitcast<vec4u>(vec4f(p,actor))) ||
        any(bitcast<vec3u>(r.g.xyz)!=bitcast<vec3u>(g))){return vec2f(-1.);}
    return vec2f(r.light.x,select(-1.,r.light.y,r.g.w==1.+f32(row)));
}
var<private> rx_saved:vec2f=vec2f(-1.);
