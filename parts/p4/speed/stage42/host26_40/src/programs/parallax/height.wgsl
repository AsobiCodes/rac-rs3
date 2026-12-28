
// Use the original wrapped bilinear fallback only where the hardware
// footprint might cross the atlas tile. All plain samples are independent.
fn paraHeight(tile:vec4f,at:vec2f,m:f32,size:f32,rim:f32,sampleZ:f32)->f32{
 let edge=min(min(at.x,1.-at.x),min(at.y,1.-at.y));
 if(edge*size>=rim){return sampleZ;}
 let low=i32(floor(m));
 return mix(tileLevel(tile,at,low),tileLevel(tile,at,i32(ceil(m))),m-floor(m)).z;
}
fn paraHeight4(tile:vec4f,st:vec2f,ray:vec2f,mip:f32,u:vec4f)->vec4f{
 let size=max(1.,tile.z*512.);
 let m=clamp(mip,0.,min(f32(textureNumLevels(atlas))-1.,log2(size)));
 let rim=.52*exp2(ceil(m));
 let a=fract(st+u.x*ray);let b=fract(st+u.y*ray);
 let c=fract(st+u.z*ray);let d=fract(st+u.w*ray);
 let x=textureSampleLevel(atlas,linear,tile.xy+a*tile.z,i32(tile.w),m).z;
 let y=textureSampleLevel(atlas,linear,tile.xy+b*tile.z,i32(tile.w),m).z;
 let z=textureSampleLevel(atlas,linear,tile.xy+c*tile.z,i32(tile.w),m).z;
 let w=textureSampleLevel(atlas,linear,tile.xy+d*tile.z,i32(tile.w),m).z;
 return vec4f(paraHeight(tile,a,m,size,rim,x),paraHeight(tile,b,m,size,rim,y),
              paraHeight(tile,c,m,size,rim,z),paraHeight(tile,d,m,size,rim,w));
}
fn paraHeight3(tile:vec4f,st:vec2f,ray:vec2f,mip:f32,u:vec3f)->vec3f{
 let size=max(1.,tile.z*512.);
 let m=clamp(mip,0.,min(f32(textureNumLevels(atlas))-1.,log2(size)));
 let rim=.52*exp2(ceil(m));
 let a=fract(st+u.x*ray);let b=fract(st+u.y*ray);let c=fract(st+u.z*ray);
 let x=textureSampleLevel(atlas,linear,tile.xy+a*tile.z,i32(tile.w),m).z;
 let y=textureSampleLevel(atlas,linear,tile.xy+b*tile.z,i32(tile.w),m).z;
 let z=textureSampleLevel(atlas,linear,tile.xy+c*tile.z,i32(tile.w),m).z;
 return vec3f(paraHeight(tile,a,m,size,rim,x),paraHeight(tile,b,m,size,rim,y),
              paraHeight(tile,c,m,size,rim,z));
}
