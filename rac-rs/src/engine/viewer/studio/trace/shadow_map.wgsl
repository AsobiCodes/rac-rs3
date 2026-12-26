// Render the committed BLAS positions directly. Every triangle touches
// every column of its expanded projection and sets every possible depth bit.
struct Chunk { span:vec4u, x:vec4f, y:vec4f, z:vec4f }
struct Poses { pivot:vec3f, count:u32, blocks:array<Chunk,32> }
@group(0) @binding(0) var<storage,read_write> atlas:array<atomic<u32>>;
@group(0) @binding(1) var<uniform> poses:Poses;
@group(0) @binding(2) var<storage,read> vertices:array<f32>;
@group(0) @binding(3) var<storage,read> indices:array<u32>;

fn vertex(index:u32)->vec4f {
 let i=indices[index]*3u;
 return vec4f(vertices[i],vertices[i+1u],vertices[i+2u],1.);
}
fn point(c:Chunk,p:vec4f)->vec3f{
 return vec3f(dot(c.x,p),dot(c.y,p),dot(c.z,p))-poses.pivot;
}
@compute @workgroup_size(128)
fn stamp(@builtin(workgroup_id) g:vec3u,@builtin(local_invocation_index) lane:u32){
 if(g.x==0u && lane==0u){
  atomicStore(&atlas[0],1u);
  atomicStore(&atlas[2],bitcast<u32>(poses.pivot.x));
  atomicStore(&atlas[3],bitcast<u32>(poses.pivot.y));
  atomicStore(&atlas[4],bitcast<u32>(poses.pivot.z));
 }
 var slot=0u;
 while(slot<poses.count && g.x>=poses.blocks[slot].span.y){slot++;}
 if(slot>=poses.count){atomicStore(&atlas[1],1u);return;}
 let c=poses.blocks[slot];
 let local=128u*(g.x-c.span.x)+lane;
 if(local>=c.span.w){return;}
 let start=3u*(c.span.z+local);
 let a=vertex(start);
 let b=vertex(start+1u);
 let d=vertex(start+2u);
 let r=point(c,a);let s=point(c,b);let t=point(c,d);
 let mag=max(abs(a),max(abs(b),abs(d)));
 let scale=max(dot(abs(c.x),mag),max(dot(abs(c.y),mag),dot(abs(c.z),mag)));
 if(!(scale<100000.)){atomicStore(&atlas[1],1u);return;}
 let slack=.004+scale*.00000382;
 let lo=(min(r,min(s,t))-slack)*8.+16.;
 let hi=(max(r,max(s,t))+slack)*8.+16.;
 if(any(lo>=vec3f(32.)) || any(hi<vec3f(0.))){return;}
 let i=vec3u(clamp(lo,vec3f(0.),vec3f(31.)));
 let j=vec3u(clamp(hi,vec3f(0.),vec3f(31.)));
 let mask=(0xffffffffu<<i.z)&(0xffffffffu>>(31u-j.z));
 for(var y=i.y;y<=j.y;y++){
  for(var x=i.x;x<=j.x;x++){atomicOr(&atlas[8u+x+32u*y],mask);}
 }
}
// Square intervals start at every column, so an arbitrary rectangular
// footprint is conservatively covered with at most four reads per query.
fn tile(i:u32,level:u32){
 let offset=1u<<(level-1u);
 let x=i%32u;let y=i/32u;
 if(max(x,y)+2u*offset>32u){return;}
 let key=8u+(level-1u)*1024u+i;
 let mask=atomicLoad(&atlas[key])|atomicLoad(&atlas[key+offset])|
          atomicLoad(&atlas[key+32u*offset])|atomicLoad(&atlas[key+33u*offset]);
 atomicStore(&atlas[key+1024u],mask);
}
@compute @workgroup_size(64) fn tile2(@builtin(global_invocation_id) id:vec3u){tile(id.x,1u);}
@compute @workgroup_size(64) fn tile4(@builtin(global_invocation_id) id:vec3u){tile(id.x,2u);}
@compute @workgroup_size(64) fn tile8(@builtin(global_invocation_id) id:vec3u){tile(id.x,3u);}
@compute @workgroup_size(64) fn tile16(@builtin(global_invocation_id) id:vec3u){tile(id.x,4u);}
