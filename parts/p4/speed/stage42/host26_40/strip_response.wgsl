// BEGIN    if(dye.w<0.){
    // Supplemental tubes belong to the fixture and its receivers. The cast
    // already samples the authored room lamps with its own shadow test.
    if(!worldReceiver){continue;}
// END // Integrated falloff of a finite line, softened by its cross section.
// BEGIN  var emitter=vec3f(0.);
 if(!actors && row>0u && room[1026].w>=0.){
  // Use the surface record for coated receivers instead of the page default.
  m=vec4f(basis.yzw,m.w);
 }
// END let response=room[tag+2u];
// BEGIN   let lit=select(0.,1.,kind==7u);
  if(!actors && kind==7u && response.x>0. && !grRegistered){
   // A patterned aperture emits through its mask, over the actual reflected light.
   let face=smoothstep(.04,.44,max(emitter.r,max(emitter.g,emitter.b)));
   let reflected=indirect+sunlit+.59*highlights;
   let cover=select(0.,face,code==7u);
   let level=max(reflected.r,max(reflected.g,reflected.b));
   color=(reflected/(1.+5.2*cover*level)+emitter*balance.w)*room[1030].w;
  }
// END color+=flashes(!actors,p,z,pos,n,v,pigment,m,color,reflector,lit,false);
