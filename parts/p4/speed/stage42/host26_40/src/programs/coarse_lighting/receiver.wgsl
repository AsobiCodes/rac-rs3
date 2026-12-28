// A full ballot at the beginning of shade makes the exclusive sum a
// physical lane number. Partial entry points (late actor masks) stay local.
var<private> coarseLane:u32=32u;
var<private> coarsePage:u32;

fn coarseStart(){
 let whole=subgroupBallot(true).x==0xffffffffu;
 let lane=subgroupExclusiveAdd(1u);
 coarseLane=select(32u,lane,whole);
}

// Consecutive rows are eight lanes apart on the usual Vulkan mapping.
// Check actual pixel separation and world distance too. Never depend on
// that layout for correctness or on a neighbour surviving a prior branch.
fn coarseOwner(p:vec2i,pos:vec3f,n:vec3f,key:u32)->u32{
 let lane=coarseLane;
 let first=lane & 0xfffffff6u;
 let live=subgroupBallot(true).x;
 let src=select(lane,first,(live & (1u<<first))!=0u);
 let signatureBits=vec4u(vec2u(p),coarsePage,key);
 let other=subgroupShuffle(signatureBits,src);
 let delta=pos-subgroupShuffle(pos,src);
 let facing=dot(n,subgroupShuffle(n,src));
 let valid=all(other.zw==signatureBits.zw) && all(abs(vec2i(other.xy)-p)<=vec2i(1))
        && dot(delta,delta)<.000625 && abs(dot(n,delta))<.003 && facing>.972;
 return select(lane,src,valid);
}
