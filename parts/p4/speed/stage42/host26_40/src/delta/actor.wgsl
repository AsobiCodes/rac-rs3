// Distinct storage and sampled views. No history from another camera,
// frame or level. The marker is written only after a strict depth win.
@group(0) @binding(39) var lateMark:texture_2d<f32>;
@group(0) @binding(40) var earlySun:texture_2d<f32>;

fn lateChanged(p:vec2i,s:u32)->bool{
 if(!tagged(s,4096u) || tagged(s,8388608u) || pages[s].info.w== -126.4375){return true;}
 if(textureLoad(lateMark,p,0).x>0.){return true;}
 let own=textureLoad(sun,p,0);
 if(any(own!=textureLoad(earlySun,p,0))){return true;}
 // Edge filtering uses neighbouring sunlight, distances and normals.
 // Check the same 3x3 even for a flat patch. Other per-pixel attributes
 // and the live material tables stay valid for both draws.
 let high=vec2i(textureDimensions(gb))-1;
 for(var j=0;j<9;j++){
  if(j==4){continue;}
  let q=clamp(p+vec2i(j%3-1,j/3-1),vec2i(0),high);
  if(textureLoad(lateMark,q,0).x>0. ||
      textureLoad(sun,q,0).x!=textureLoad(earlySun,q,0).x){return true;}
 }
 return false;
}

fn lateActor(id:vec3u,metalOn:bool){
 let p=vec2i(id.xy);
 if(any(p>=vec2i(textureDimensions(gb)))){return;}
 let s=textureLoad(gb,p,0).w&4095u;
 if(!tagged(s,128u)){return;}
 if(lateChanged(p,s)){
  shade(id,true,metalOn);
 }else{
  // Radiance here denotes the temporary output. lit is the earlier
  // color. finishOut already holds the same receiver's normal/roughness.
  textureStore(radiance,p,textureLoad(lit,p,0));
 }
}
@compute @workgroup_size(8,8) fn lateActorLight(@builtin(global_invocation_id) id:vec3u){
 PREPARE_RIG
 lateActor(id,false);
}
@compute @workgroup_size(8,8) fn lateActorMetal(@builtin(global_invocation_id) id:vec3u){
 PREPARE_RIG
 lateActor(id,true);
}
