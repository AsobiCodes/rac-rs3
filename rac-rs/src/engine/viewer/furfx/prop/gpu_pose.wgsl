
struct Skin { a:vec4f, b:vec4f, c:vec4f, l:vec4f }
@group(0) @binding(2) var<storage,read> skin_input:array<Skin>;
@group(0) @binding(3) var<storage,read_write> skin_output:array<Skin>;
@group(0) @binding(4) var<uniform> skin_slot:vec4u;
fn skin_out(p:vec3f,t:vec2f,n:vec3f,c:vec4f,l:vec4f)->Skin {
    return Skin(vec4f(p,t.x),vec4f(t.y,n),c,l);
}
@compute @workgroup_size(64) fn skin_main(@builtin(global_invocation_id) id:vec3u) {
    if(id.x>=skin_slot.y){return;}
    let v=skin_input[id.x];
    skin_output[id.x]=vs_props_pose(v.a.xyz,vec2f(v.a.w,v.b.x),v.b.yzw,v.c,v.l,vec2u(skin_slot.x,id.x));
}
