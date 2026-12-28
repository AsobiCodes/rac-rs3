// For p = 8*g + lane, floor((p-2)/4) spans 2*g-1 through 2*g+1.
// The wide loop adds [-1,2]. Clamp each cell before the depth lookup,
// retaining duplicate edge samples and the original depth coordinates.
var<workgroup> acceptAir:array<vec4f,36>;
var<workgroup> acceptAirZ:array<f32,36>;
fn stageAir6(id:vec3u){
 let lane=(id.y%8u)*8u+id.x%8u;
 if(lane<36u){
  let i=vec2i(id.xy/8u)*2+vec2i(i32(lane%6u),i32(lane/6u))-2;
  let q=clamp(i,vec2i(0),vec2i(textureDimensions(air))-1);
  acceptAir[lane]=textureLoad(air,q,0);
  acceptAirZ[lane]=min(dist(q*4+2),260.);
 }
 workgroupBarrier();
}
