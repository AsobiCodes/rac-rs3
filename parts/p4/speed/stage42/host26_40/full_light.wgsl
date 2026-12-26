// Seven full-precision values per native pixel. No interpolation or history.
struct LitBundle{
  ink:array<vec4f,3686400>,
  sx:array<f32,3686400>,sy:array<f32,3686400>,sz:array<f32,3686400>
}
@group(0) @binding(33) var<storage,read_write> fullLit:LitBundle;
var<private> writing:bool=false;
fn saveFull(i:u32,light:Incident,contact:f32){
 fullLit.ink[i]=vec4f(light.diffuse,contact);
 fullLit.sx[i]=light.specular.x;
 fullLit.sy[i]=light.specular.y;
 fullLit.sz[i]=light.specular.z;
}
fn readFull(i:u32)->Incident{
 return Incident(fullLit.ink[i].xyz,vec3f(fullLit.sx[i],fullLit.sy[i],fullLit.sz[i]));
}
@compute @workgroup_size(16,16) fn vgCollect(@builtin(global_invocation_id) id:vec3u){
 writing=true;shade(id,false,false);
}
@compute @workgroup_size(16,16) fn vgCollectMetal(@builtin(global_invocation_id) id:vec3u){
 writing=true;shade(id,false,true);
}
