// The descriptor carries the host texture registry row, including row zero.
// Body and colour-tail use the same material. Only reflected pigment is dyed.
fn grSurface(src:ActorCoat,raw:vec3f,tint:vec3f,uv:vec2f,lod:f32,pos:vec3f,row:u32)->ActorCoat{
 var a=src;
 let tag=1040u+row*5u;let coatRow=room[tag];let c=room[tag+2u];
 let col=castCodes(raw);let paint=col*col*(.79+.21*col);
 a.ink=paint*clamp(tint,vec3f(0.),vec3f(1.65));
 a.finish=vec4f(coatRow.yzw,coatRow.z);
 a.glow=vec3f(0.);
 if(c.x>0.){
  let rect=room[tag+4u];var energy=c.x;
  if(rect.z>0.){energy*=mix(.15,1.,reliefTile(rect,uv,max(0.,lod+6.68)).w);}
  let above=smoothstep(.15,.83,max(col.r,max(col.g,col.b)));
  a.glow=paint*energy*(.41+.97*above);
  if(c.z==4.){a.glow*=.921+.079*sin(uv.y*419.+cam.now.w*6.);}
  if(c.z==5.){a.glow*=(.883+.096*sin(cam.now.w*1.34+uv.x*5.7+uv.y*6.28))*(.3+.68*above);}
  if(c.z==7.){a.ink*=.157;a.finish.x=max(a.finish.x,.387);a.finish.z*=.226;}
 }
 // at_props is evaluated for placed surfaces, never for a scenery swatch.
 let rel=pos-grAnchor();
 if(length(rel)<1.86 && rel.z>.35){
  let green=smoothstep(.027,.121,col.g-max(col.r,col.b))*smoothstep(.094,.365,col.g);
  let cyan=smoothstep(.16,.47,min(col.b,col.g)-col.r);
  a.glow+=vec3f(.086,.906,.051)*green+vec3f(.04,.47,.69)*cyan;
 }
 return a;
}
// at_shade also tests the resolved pigment, after the material response.
fn grLens(ink:vec3f,pos:vec3f)->vec3f{
 let rel=pos-grAnchor();
 if(length(rel)>=1.17 || rel.z<=.38){return vec3f(0.);}
 let col=sqrt(max(ink,vec3f(0.)));
 return vec3f(.081,.58,.051)*smoothstep(.021,.102,col.g-max(col.r,col.b))*smoothstep(.092,.259,col.g);
}
