 var iceFilm=vec4f(.0);
 if(icePage){
  // Moving ice uses its interpolated, object-local chart. The optical
  // layer follows the bob of the platform rather than the waterline.
  let localIce=vec3f((uv-vec2f(.5))*24.,(f32(g.z&65535u)/65535.-.5)*12.);
  let grainPosition=select(pos,localIce*.95+vec3f(.7,.3,1.08),mobileIce);
  let ice=glacierFace(grainPosition,normal(g,d),v,length(pos-eye()));
  n=ice.n;
  material=ice.body;
  base=ice.body;
  m=vec4f(ice.rough,.0,.135,.82);
  iceFilm=vec4f(ice.frost,ice.milk,ice.glass,ice.speck);
  if(mobileIce){
   let cap=smoothstep(.22,.91,normal(g,d).z);
   let cryo=vec3f(.056,.41,.53)*(.65+.35*ice.glass);
   let rime=vec3f(.44,.67,.75)*(.69+.26*ice.frost);
   material=ice.body*1.07+mix(cryo,rime,cap)*(.44+.26*ice.milk);
   base=material;
   m.x=mix(ice.rough,max(.26,ice.rough),cap);
   iceFilm.x=mix(ice.frost,.72,.56*cap);
  }
 }else if(rockPage){
  let stone=rockFace(pos,normal(g,d),v,length(pos-eye()),room[1028].xyz);
  n=stone.n;
  // The unlit art retains mineral color, baked gradients and authored
  // emissive seams. Only the surface response and weathering change here.
  let dye=stonePigment(mix(tex.rgb,material,.21),pos,n);
  material=dye*stone.color*(.92+.19*stone.cavity);
  m.x=stone.rough;
  m.y=.0;
  m.z=.0;
  terrainAO*=stone.cavity;
  rockSun=stone.sun;
  base=material;
 }

 if(rootPage){
  let density=saturate((1.-rawBake.b)*1.054);
  if(density>.01){
   let ivy=rootTint(pos,n,length(pos-eye()),density);
   material=mix(material,ivy.rgb,ivy.w*.79);base=material;
   terrainAO*=1.-ivy.w*.23;
   m.x=mix(m.x,.58,ivy.w);
  }
 }else if(!actors && pages[slot].info.w<= -81. && pages[slot].info.w>= -85. && z<175.){
  let roleID= -pages[slot].info.w;
  let ink=select(material,tex.rgb,roleID==85.);
  let crafted=handFinish(Workshop(ink,n,m.x,m.y,m.z,1.),normal(g,d),v,pos,z,p,d,slot,uv,lod,roleID);
  let blend=1.-smoothstep(80.,173.,z);
  material=mix(material,crafted.tint,blend);
  base=mix(base,crafted.tint*(.43+.57*bake),blend);
  n=stoneUnit(mix(n,crafted.normal,blend));
  m.x=mix(m.x,crafted.rough,blend);
  m.y=mix(m.y,crafted.metal,blend);
  m.z=mix(m.z,clamp(crafted.coat,0.,1.),blend);
  terrainAO*=mix(1.,crafted.shade,blend);
 }
