
// Style 52 (crowd/liquid.rs): info.w = -(8192 + layer of the companion + 2048 * look), gain = the weapon's turn (quaternion without its
// fourth number, never negative) and -(length of the window in the world). `bits` = the place in the liquid (visibility.wgsl).
fn liquidGlow(uv:vec2f,layer:i32,lod:f32)->f32{return castCodes(textureSampleLevel(med,linear,uv,layer,max(0.,lod+9.-f32(8u-textureNumLevels(med)))).rgb).b;}
fn liquidWindow(uv:vec2f,lod:f32,bits:u32,n:vec3f,v:vec3f,z:f32,slot:u32)->ActorCoat{
 let pg=pages[slot];let code=-pg.info.w-8192.;let look=floor(code/2048.);let layer=i32(code-look*2048.);
 let raw=textureSampleLevel(med,linear,uv,i32(pg.info.y),max(0.,lod+9.-f32(8u-textureNumLevels(med)))).rgb;
 var a=bodyPage(raw,vec3f(1.),uv,lod,-8192.-f32(layer));
 let glass=smoothstep(.10,.35,liquidGlow(uv,layer,lod));
 if(glass<=0.){return a;}
 let q=vec3f(f32(bits&2047u)/2047.,f32((bits>>11u)&2047u)/2047.,f32(bits>>22u)/1023.);
 let turn=vec4f(pg.gain.xyz,sqrt(max(0.,1.-dot(pg.gain.xyz,pg.gain.xyz))));
 let nv=max(dot(n,v),.15);
 let px=z*cam.r.w/1280./max(-pg.gain.w,.001);
 let wide=clamp(exp2(lod)/max(px,.00001)*.13,.0005,.10);
 var frame=0.;
 for(var k=0;k<16;k++){
  let t=f32(k)*2.3999632;let far=wide*sqrt((f32(k)+.5)/16.);
  frame+=1.-smoothstep(.10,.35,liquidGlow(clamp(uv+vec2f(cos(t),sin(t))*far,vec2f(0.),vec2f(1.)),layer,log2(far*.25)));
 }
 let rim=castCodes(textureSampleLevel(med,linear,uv,layer,max(0.,lod+9.-f32(8u-textureNumLevels(med)))).rgb).g;
 let l=lq_glass(u32(look),q,liquidTurn(turn,n),liquidTurn(turn,v),px/sqrt(nv),cam.now.w,max(frame/16.,lq_rim(rim)));
 a.ink=mix(a.ink,mix(vec3f(.002,.008,.014),vec3f(.50,.66,.74),l.frost),glass);
 a.finish=mix(a.finish,vec4f(mix(.07,.55,l.frost),0.,.95*(1.-l.frost)*lq_coat(),.95*(1.-l.frost)*lq_coat()),glass);
 a.glow=mix(vec3f(0.),l.light*1.6+lq_shine(n,v,l.frost,px),glass);a.ao=mix(a.ao,1.,glass);
 return a;
}
fn liquidTurn(t:vec4f,p:vec3f)->vec3f{return p+2.*cross(-t.xyz,cross(-t.xyz,p)+t.w*p);}
