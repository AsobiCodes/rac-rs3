// Exact empty-space query against current posed geometry. Bounds are
// relative to the receiver. An invalid or partial footprint always traces.
@group(0) @binding(32) var<storage,read> smData:array<u32>;
fn smEmpty(low:vec3f,high:vec3f,p:vec3f)->bool{
 if(smData[0]!=1u || smData[1]!=0u){return false;}
 let pivot=bitcast<vec3f>(vec3u(smData[2],smData[3],smData[4]));
 let offset=p-pivot;
 let a=(offset+low-.01)*8.+16.;
 let b=(offset+high+.01)*8.+16.;
 if(!all((a>=vec3f(0.)) & (b<vec3f(32.)) & (a<=b))){return false;}
 let i=vec3u(a);let j=vec3u(b);
 let width=j.xy-i.xy+1u;
 let level=min(4u,firstLeadingBit(max(width.x,width.y)));
 let edge=1u<<level;
 // In each dimension, two intervals of length edge cover the footprint.
 // Shorter dimensions expand conservatively and remain inside the grid.
 let lo=min(i.xy,vec2u(32u-edge));
 let hi=max(lo,max(j.xy+1u,vec2u(edge))-edge);
 let src=8u+level*1024u;
 let mask=smData[src+lo.x+32u*lo.y]|smData[src+hi.x+32u*lo.y]|
          smData[src+lo.x+32u*hi.y]|smData[src+hi.x+32u*hi.y];
 let bits=(0xffffffffu<<i.z)&(0xffffffffu>>(31u-j.z));
 return (mask&bits)==0u;
}
