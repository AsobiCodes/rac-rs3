// Same current emitter, same surface. Share only the blocker decision.
// Wet highlights, wrapped diffuse, falloff and strip shape remain local.
fn coarseBlocked(p:vec2i,pos:vec3f,n:vec3f,w:vec3f,width:f32,i:u32)->u32{
 var owner=coarseLane;
 if(coarseLane<32u){owner=coarseOwner(p,pos,n,i);}
 var answer=0u;
 if(owner==coarseLane){answer=COARSE_TRACE;}
 if(coarseLane>=32u){return answer;}
 // An implementation can split a wave after a divergent ray query.
 // If the original owner is absent here, trace this receiver instead.
 let live=subgroupBallot(true).x;
 let present=(live & (1u<<owner))!=0u;
 let sharedHit=subgroupShuffle(answer,select(coarseLane,owner,present));
 if(!present){return COARSE_TRACE;}
 return sharedHit;
}
