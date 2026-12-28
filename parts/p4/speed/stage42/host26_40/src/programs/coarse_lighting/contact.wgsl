fn grContact(px:vec2i,pos:vec3f,gn:vec3f,dst:f32)->f32{
 let feet=dst<1.38 && gn.z>.51;
 var owner=coarseLane;
 if(coarseLane<32u){owner=coarseOwner(px,pos,gn,select(0u,1u,feet));}
 var shadeAO=1.;
 if(owner==coarseLane){shadeAO=coarseProbe(px,pos,gn,dst);}
 if(coarseLane>=32u){return shadeAO;}
 let present=(subgroupBallot(true).x & (1u<<owner))!=0u;
 let value=subgroupShuffle(shadeAO,select(coarseLane,owner,present));
 if(!present){return coarseProbe(px,pos,gn,dst);}
 return value;
}
