// 8x8 output, radius-three detail/plane neighbourhood and radius-two
// reflection neighbourhood. Keep the actual textureLoad coordinates,
// including off-image reads. No clamp at a workgroup or picture edge.
var<workgroup> acceptLit:array<vec4f,196>;
var<workgroup> acceptGB:array<vec4u,196>;
var<workgroup> acceptZ:array<f32,196>;
var<workgroup> acceptD:array<f32,196>;
var<workgroup> acceptGloss:array<vec4f,144>;
var<workgroup> acceptAir:array<vec4f,36>;
var<workgroup> acceptAirZ:array<f32,36>;
var<workgroup> acceptNow:array<vec4f,100>;

fn acceptLane(id:vec3u)->u32{return (id.y%8u)*8u+id.x%8u;}
fn acceptOffset(id:vec3u,n:i32)->i32{return i32(id.y%8u)*n+i32(id.x%8u);}
fn acceptPoint(k:u32,n:u32)->vec2i{return vec2i(i32(k%n),i32(k/n));}

fn acceptStage(id:vec3u){
 let origin=vec2i(id.xy/8u)*8;
 let lane=acceptLane(id);
 for(var k=lane;k<196u;k+=64u){
  let q=origin+acceptPoint(k,14u)-3;
  let z=textureLoad(depth,q,0);
  acceptZ[k]=z;
  acceptD[k]=acceptDistance(z);
  acceptLit[k]=textureLoad(lit,q,0);
  acceptGB[k]=textureLoad(gb,q,0);
 }
 for(var k=lane;k<144u;k+=64u){
  acceptGloss[k]=textureLoad(gloss,origin+acceptPoint(k,12u)-2,0);
 }
 // floor((p-2)/4) spans three grid points on each axis. The wide
 // fallback visits offsets -1 to +2, hence a 6x6 quarter-grid patch.
 if(lane<36u){
  let i=origin/4+acceptPoint(lane,6u)-2;
  let q=clamp(i,vec2i(0),vec2i(textureDimensions(air))-1);
  acceptAir[lane]=textureLoad(air,q,0);
  acceptAirZ[lane]=min(dist(q*4+2),260.);
 }
 workgroupBarrier();
}

fn acceptHistoryInput(id:vec3u){
 let origin=vec2i(id.xy/8u)*8;
 for(var k=acceptLane(id);k<100u;k+=64u){
  acceptNow[k]=textureLoad(current,origin+acceptPoint(k,10u)-1,0);
 }
 workgroupBarrier();
}
