struct E28Log { count:atomic<u32>, activeField:u32, rows:array<vec4f> }
@group(0) @binding(55) var<storage,read_write> e28:E28Log;
fn e28row(xy:vec2f,depth:f32,style:f32,pig:vec3f,fill:vec3f,probeRGB:vec3f,key:vec3f,local:vec3f,spec:vec3f,vis:vec3f,emit:vec3f,rgb:vec3f) {
 if(e28.activeField!=400u || any(xy<vec2f(1020.,580.)) || any(xy>=vec2f(1390.,985.))){return;}
 let k=atomicAdd(&e28.count,1u)*8u;
 if(k+7u>=arrayLength(&e28.rows)){return;}
 e28.rows[k]=vec4f(xy,depth,style);
 e28.rows[k+1u]=vec4f(pig,fill.r);
 e28.rows[k+2u]=vec4f(fill.gb,probeRGB.rg);
 e28.rows[k+3u]=vec4f(probeRGB.b,key);
 e28.rows[k+4u]=vec4f(local,spec.r);
 e28.rows[k+5u]=vec4f(spec.gb,vis.rg);
 e28.rows[k+6u]=vec4f(vis.b,emit);
 e28.rows[k+7u]=vec4f(rgb,0.);
}
