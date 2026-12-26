// Per scene, two independent groups of up to 24 static visibility results
// per screen sample. Only the single full-screen invocation writes this slot.
// The original tap sequence is deterministic in pixel, segment and strip.
struct SV { p:vec3f, known:u32, ray:vec3f, opened:u32, strip:vec4f }
@group(0) @binding(20) var<storage,read_write> sv_table:array<SV>;
var<private> sv_live:bool;
var<private> sv_slot:u32;
var<private> sv_i:u32;
var<private> sv_value:SV;
var<private> sv_use:bool;
fn sv_begin(p:vec3f,ray:vec3f,strip:vec4f){
    sv_use=sv_live && sv_i<2u;
    if(!sv_use){return;}
    let xy=vec2u(st_pixel);
    sv_slot=2u*(xy.y*2560u+xy.x)+sv_i;
    sv_i++;
    sv_value=sv_table[sv_slot];
    if(any(bitcast<vec3u>(sv_value.p)!=bitcast<vec3u>(p)) ||
       any(bitcast<vec3u>(sv_value.ray)!=bitcast<vec3u>(ray)) ||
       any(bitcast<vec4u>(sv_value.strip)!=bitcast<vec4u>(strip))){
        sv_value=SV(p,0u,ray,0u,strip);
    }
}
fn sv_sample(p:vec3f,ray:vec3f,bias:f32,index:u32)->f32{
    if(!sv_use){return st_clear(p,ray,bias,3u);}
    let bit=1u<<index;
    if((sv_value.known&bit)==0u){
        if(st_clear(p,ray,bias,1u)>.5){sv_value.opened|=bit;}
        sv_value.known|=bit;
    }
    if((sv_value.opened&bit)==0u){return 0.;}
    return st_clear(p,ray,bias,2u);
}
fn sv_end(x:f32)->f32{
    if(sv_use){sv_table[sv_slot]=sv_value;}
    return x;
}
