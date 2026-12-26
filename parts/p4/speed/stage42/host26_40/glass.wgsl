@group(0) @binding(0) var<uniform> lensView:array<vec4f,6>;
@group(0) @binding(1) var depth:texture_depth_2d;
@group(0) @binding(2) var field:texture_2d<f32>;
@group(0) @binding(3) var wrap:sampler;
@group(0) @binding(4) var beam_out:texture_storage_2d<rgba16float,write>;
@group(0) @binding(5) var beam:texture_2d<f32>;
@group(0) @binding(6) var volume_out:texture_storage_2d<rgba16float,write>;
@group(0) @binding(7) var volume:texture_2d<f32>;
@group(0) @binding(8) var opaque:texture_2d<f32>;
@group(0) @binding(9) var lens:texture_2d<f32>;
@group(0) @binding(10) var water_out:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(11) var water:texture_2d<f32>;
@group(0) @binding(12) var final_out:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(13) var<storage,read> tiles:array<f32>;
const extinction=vec3f(.1003,.0671,.0371);
fn ray(p:vec2f)->vec3f {let r=(p-vec2f(1280,720)-vec2f(lensView[1].w,lensView[2].w))*vec2f(1,-1)/lensView[0].z;return lensView[4].xyz+r.x*lensView[2].xyz+r.y*lensView[3].xyz;}
fn zAt(p:vec2i)->f32{return min(40.,.075/max(.0001,textureLoad(depth,clamp(p,vec2i(0),vec2i(2559,1439)),0)));}
fn below(d:vec3f)->bool{
 // Compare at the pane seam in the local frame as the host eye translates.
 let p=lensView[5];let origin=lensView[1].xyz;
 let y=p.x+p.y*p.z;
 let cut=p.z/max(.01,y);
 return d.z<cut+(p.w-cut)-origin.z/max(.01,y-origin.y)+origin.y*cut/max(.01,y-origin.y);
}
fn start(d:vec3f)->f32{
 if lensView[5].x<0. {return lagoonEntry(d).x;}
 let upper=(lensView[5].x-lensView[1].y+lensView[5].y*lensView[1].z)/max(.1,d.y-lensView[5].y*d.z);
 let lower=(lensView[5].z-lensView[1].z)/min(-.01,d.z);
 return select(upper,lower,below(d));
}
fn litUV(p:vec3f)->vec2f{return p.xy+p.z*vec2f(.57,.23);}
fn visibility(p:vec3f)->f32{
 let circ=lensView[5].x<0.;
 let tc=select((litUV(p)+vec2f(22,0))/44.,litUV(p)/88.+.5,circ);
 let h=textureSampleLevel(field,wrap,tc,0.).r*30.-12.;
 return smoothstep(-.4,.15,p.z-h);
}
@compute @workgroup_size(8,8)
fn shafts(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy);let v=vec2f(p*2)+1.;let d=ray(v);
 let end=zAt(p*2);let entry=start(d);let len=max(0.,end-entry);
 if tiles[(id.y/8u)*160u+id.x/8u]<5.1 || len<.01{textureStore(beam_out,p,vec4f(0));return;}
 let time=lensView[0].x;
 let j=.43+.027*textureLoad(field,p%vec2i(1024),0).a;
 var light=0.;
 for(var i=0;i<4;i++){
    let q=lensView[1].xyz+d*(entry+len*(f32(i)+j)*.25);
    let st=litUV(q);
    let broad=textureSampleLevel(field,wrap,st*vec2f(.029,.013)+time*vec2f(.004,-.002),0.).g;
    let thin=textureSampleLevel(field,wrap,st*vec2f(.023,.011)-time*vec2f(.006,.003),0.).b;
    let k=smoothstep(.35,.76,broad)*(.37+.96*smoothstep(.29,.7,thin));
    light+=visibility(q)*(.11+1.48*k)*smoothstep(-2.3,6.6,q.z);
 }
 textureStore(beam_out,p,vec4f(light*.25,len*length(d),d.z,end));
}
@compute @workgroup_size(8,8)
fn scatter(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy);let s=textureLoad(beam,p,0);
 if s.y==0.{textureStore(volume_out,p,vec4f(0));return;}
 let d=normalize(ray(vec2f(p*2)+1.));
 let mu=dot(d,normalize(vec3f(-.57,-.23,1.)));let g=.43;
 let phase=(1.-g*g)*inverseSqrt(pow(1.+g*g-2.*g*mu,3.));
 let tint=mix(vec3f(.003,.063,.215),vec3f(.021,.356,.78),smoothstep(-.12,.34,s.z));
 let rgb=(1.-exp(-extinction*s.y))*(tint*(.85+.24*phase)+vec3f(.51,.68,.78)*s.x*.68);
 textureStore(volume_out,p,vec4f(rgb,s.y));
}
@compute @workgroup_size(8,8)
fn caustics(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy);let d=ray(vec2f(p)+.5);let z=zAt(p);let hit=lensView[1].xyz+d*z;
 let c=textureLoad(opaque,p,0).rgb;let meters=(z-start(d))*length(d);
 if meters<=0.{textureStore(water_out,p,vec4f(c,1.));return;}
 let q=litUV(hit);let time=lensView[0].x;
 let a=textureSampleLevel(lens,wrap,q*.163+vec2f(.052,.029)*time,0).x;
 let b=textureSampleLevel(lens,wrap,q*.235+vec2f(-.061,.052)*time,0).y;
 let du=lensView[1].xyz+ray(vec2f(p)+vec2f(1.5,.5))*zAt(p+vec2i(1,0))-hit;
 let dv=lensView[1].xyz+ray(vec2f(p)+vec2f(.5,1.5))*zAt(p+vec2i(0,1))-hit;
 let n=abs(normalize(cross(du,dv)).z);
 let waves=min(a*b*20.,2.64)*(.25+.75*n)*(.27+.73*visibility(hit));
 let fog=textureSampleLevel(volume,wrap,(vec2f(p)+.5)/vec2f(2560.,1440.),0.);
 var scatterRGB=fog.rgb;
 if abs(fog.w-meters)>1.2{
   let raw=textureLoad(volume,p/2,0);
   // Reconstruct from the closest depth among all four footprint samples.
   let t0=p/2;let side=(p%vec2i(2))*2-1;
   var best=raw;
   for(var k=1;k<4;k++){
     let probe=textureLoad(volume,clamp(t0+side*vec2i(k&1,k>>1),vec2i(0),vec2i(1279,719)),0);
     if abs(probe.w-meters)<abs(best.w-meters){best=probe;}
   }
   let ratio=(1.-exp(-extinction*meters))/max(vec3f(.0001),1.-exp(-extinction*best.w));
   let sky=mix(vec3f(.003,.06,.22),vec3f(.021,.36,.78),smoothstep(-.12,.34,d.z));
   scatterRGB=select((1.-exp(-extinction*meters))*sky,best.rgb*ratio,best.w>.06);
 }
 let trans=exp(-extinction*meters*1.54);
 let receiver=select(c*1.14,c*1.16,z<6.86);
 let base=select(receiver*(.92+.29*waves),vec3f(.014,.22,.52),z>39.98);
 let col=sqrt(max(vec3f(0),base*base*trans+scatterRGB*vec3f(.67,.89,1.)));
 textureStore(water_out,p,vec4f(col,1.));
}
@compute @workgroup_size(8,8)
fn glass(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy);let uv=(vec2f(p)+.5)/vec2f(2560,1440);let d=ray(vec2f(p)+.5);
 var c=textureLoad(water,p,0).rgb;
 let distance=start(d);let pos=lensView[1].xyz+distance*d;
 if zAt(p)>distance {
   let circ=lensView[5].x<0.;
   let chart=select(pos.xz,lagoonChart(pos),circ);
   // The wet edge lies where a pane meets its frame. On the floor pane that is its rim: its height alone made the whole pane an edge,
   // and pale torn streaks as of a water surface lay on the glass. lensView[6].z = 0: as before.
   let level=abs(min(pos.z-lensView[5].z,lensView[5].w-pos.z));
   let rim=-lensView[5].x+lensView[5].y*lensView[5].z-length(pos.xy);
   let flat=circ && lensView[6].z>.5 && lagoonEntry(d).y>.5;
   let gasket=select(level,abs(rim),flat);
   let edge=select(max(smoothstep(1.19,2.38,abs(pos.x)),1.-smoothstep(-.7,-.1,pos.z)),
                   .17+.83*(1.-smoothstep(.0,.56,gasket)),circ);
   let drops=textureSampleLevel(field,wrap,chart*.87,0.);
   let smudge=smoothstep(.55,.79,drops.b)*edge*select(1.,smoothstep(.17,1.,edge),flat);
   let offset=clamp((drops.ba-.5)*(1.+2.*smudge),vec2f(-1.5),vec2f(1.5));
   let tap=clamp(uv+offset/vec2f(2560.,1440.),vec2f(.0004),vec2f(.9996));
   if zAt(vec2i(tap*vec2f(2560.,1440.)))>distance{c=textureSampleLevel(water,wrap,tap,0.).rgb;}
   let gx=textureLoad(water,p+vec2i(1,0),0).rgb;
   let gy=textureLoad(water,p+vec2i(0,1),0).rgb;
   let k=smoothstep(.04,.44,length(c-gx)+length(c-gy));
   if k>.01{
     let m=gx+gy+textureLoad(water,p-vec2i(1,0),0).rgb+textureLoad(water,p-vec2i(0,1),0).rgb;
     c=mix(c,m*.25,k*.36);
   }
   var facet=select(normalize(vec3f(0,-1,lensView[5].y)),vec3f(0,0,1),below(d));
   if circ{facet=lagoonGlass(pos,d);}
   let cosine=abs(dot(normalize(d),facet));
   let fres=.013+.85*pow(1.-cosine,5);
   let strip=exp(-236.*pow(abs(pos.z-.85+.16*chart.x),2.));
   c=mix(c,vec3f(.13,.41,.62)+vec3f(.35,.62,.75)*strip,fres+.077*smudge);
   c+=vec3f(.06,.09,.11)*smudge*smudge;
 } else {
   // Weak bounced light on the dry side of the window, in station coordinates.
   let hull=d*zAt(p);
   let k=vec2f(hull.x+.31*hull.y+.15*hull.z,hull.z+.24*hull.y);
   let stripe=textureSampleLevel(lens,wrap,k*.096+lensView[0].x*vec2f(.012,.009),0.).x;
   let amt=clamp(c.b-.12,0.,.78)*smoothstep(.2,2.,hull.y);
   c+=vec3f(.13,.21,.24)*amt*stripe;
 }
 textureStore(final_out,p,vec4f(c,1.));
}