// Same-frame f32 lighting for the actual extent, one pair of vec4 per pixel.
// This is never bound for maps that use a moving-light field.
struct LocalPair {
 ink: vec4f,
 gloss: vec4f,
}
@group(0) @binding(33) var<storage,read_write> localPairs:array<LocalPair>;
var<private> writing:bool=false;
fn saveFull(i:u32,light:Incident,contact:f32){
 localPairs[i]=LocalPair(vec4f(light.diffuse,contact),vec4f(light.specular,0.));
}
fn readFull(i:u32)->Incident{
 return Incident(localPairs[i].ink.xyz,localPairs[i].gloss.xyz);
}
@compute @workgroup_size(8,8) fn vgCollect(@builtin(global_invocation_id) id:vec3u){
 writing=true;shade(id,false,false);
}
@compute @workgroup_size(8,8) fn vgCollectMetal(@builtin(global_invocation_id) id:vec3u){
 writing=true;shade(id,false,true);
}
