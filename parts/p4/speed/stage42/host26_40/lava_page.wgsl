// Lava that a map has as plain ground (lava_page.rs): a slow stream round the little moon. LV_AT = middle of the stream (xyz) and metres
// from its spring (w), LV_TO = the way it runs there; LV_BALL = middle and radius of the moon's lava. All in metres and in three dimensions: no joints, no stretched places.
struct LvSkin{heat:f32,crust:f32,vein:f32,slope:vec3f}
fn lvHash(i:vec3i)->vec3f{
 var u=bitcast<vec3u>(i)*vec3u(1597334677u,3812015801u,2798796415u);
 var h=(u.x^u.y^u.z)*vec3u(1597334677u,3812015801u,2798796415u);h=(h^(h>>vec3u(15u)))*vec3u(2246822519u);h^=h>>vec3u(13u);
 return vec3f(h&vec3u(0xffffffu))/16777215.;
}
fn lvNoise(q:vec3f)->f32{
 let i=vec3i(floor(q));let f=q-floor(q);let u=f*f*(3.-2.*f);
 let a=mix(mix(lvHash(i).x,lvHash(i+vec3i(1,0,0)).x,u.x),mix(lvHash(i+vec3i(0,1,0)).x,lvHash(i+vec3i(1,1,0)).x,u.x),u.y);
 let b=mix(mix(lvHash(i+vec3i(0,0,1)).x,lvHash(i+vec3i(1,0,1)).x,u.x),mix(lvHash(i+vec3i(0,1,1)).x,lvHash(i+vec3i(1,1,1)).x,u.x),u.y);
 return mix(a,b,u.z);
}
// The skin at a place that travels with the stream. fp = width of a pixel there.
fn lvSkin(at:vec3f,t:f32,fp:f32)->LvSkin{
 let big=lvNoise(at*.23);
 let bend=vec3f(lvNoise(at*.9+3.7),lvNoise(at*.9+vec3f(9.1,2.3,5.9)),lvNoise(at*.9+vec3f(1.3,8.8,4.1)))-.5;
 let q=(at+bend*1.0)*.88;let fl=floor(q);let f=q-fl;
 var d1=9.;var d2=9.;var o1=vec3f(0.);var o2=vec3f(0.);var id=0.;
 for(var k=0;k<27;k++){
  let o=vec3i(k%3,(k/3)%3,k/9)-1;let h=lvHash(vec3i(fl)+o);let r=vec3f(o)+.12+.76*h-f;let d=dot(r,r);
  if(d<d1){d2=d1;o2=o1;d1=d;o1=r;id=h.y;}else if(d<d2){d2=d;o2=r;}
 }
 // Distance to the border between the two nearest plates, in metres.
 let gap=dot(.5*(o1+o2),normalize(o2-o1+1.e-4))/.88;
 let fine=lvNoise(at*3.1)*.6+lvNoise(at*7.3)*.4;
 let near=1.-smoothstep(.10,.5,fp);
 // How far the plates have grown: wide open lava, floes, or a closed skin with thin cracks.
 let open=mix(.46,.05,smoothstep(.36,.76,big*.72+id*.28))+.10*(fine-.5)*near;
 let soft=max(.028,fp*1.1);
 var s:LvSkin;
 s.crust=smoothstep(open-soft,open+soft,gap);
 s.heat=exp(-max(0.,gap-open)*11.)*s.crust+(1.-s.crust);
 // Bright threads in the open lava.
 let a=lvNoise(at*1.25+bend*2.2);let b=lvNoise(at*2.9+bend*3.1+vec3f(0.,0.,t*.05));
 let w=.034+fp*.5;
 s.vein=(1.-smoothstep(0.,w*2.4,abs(a-.5)))*.75+(1.-smoothstep(0.,w*3.,abs(b-.5)))*.38*near;
 let lip=smoothstep(open-soft,open+.05,gap)*(1.-smoothstep(open+.05,open+.26,gap));
 s.slope=normalize(o2-o1+1.e-4)*lip*.9+near*.75*(vec3f(lvNoise(at*5.1+.7),lvNoise(at*5.1+11.3),lvNoise(at*5.1+23.9))-.5)*(.25+.75*s.crust);
 return s;
}
// The bed rolled out: to = way of the stream, run = metres from the spring, side = metres from the middle.
struct LvWay{to:vec3f,run:f32,side:f32,far:f32}
fn lvWay(pos:vec3f,up:vec3f)->LvWay{
 var to=vec3f(0.);var near=1.e6;var sum=0.;var run=0.;var side=0.;
 for(var i=0;i<LV_N;i++){
  let r=pos-LV_AT[i].xyz;let d=dot(r,r);near=min(near,d);if(d>400.){continue;}
  let w=1./((d+1.)*(d+1.)*(d+1.));let a=LV_TO[i];
  to+=a*w;sum+=w;run+=w*(LV_AT[i].w+dot(r,a));side+=w*dot(r,cross(up,a));
 }
 return LvWay(to,run/max(sum,1.e-12),side/max(sum,1.e-12),sqrt(near));
}
fn lvBall(pos:vec3f)->i32{return select(1,0,distance(pos,LV_BALL[0].xyz)<LV_BALL[0].w+20.);}
// Colour, roughness and how much it mirrors.
struct LvLook{light:vec3f,n:vec3f,rough:f32,mirror:f32}
fn lvLook(p:vec2i,slot:u32,pos:vec3f,v:vec3f,z:f32,sun:f32,sky:vec3f,t:f32)->LvLook{
 let ball=lvBall(pos);let up=normalize(pos-LV_BALL[ball].xyz);
 let fp=z*cam.r.w/1280./max(.2,dot(up,v));
 var s:LvSkin;
 if(ball==0){
  // The skin is carried along the bed and turned back into the world.
  let way=lvWay(pos,up);let to=normalize(way.to-up*dot(way.to,up)+1.e-5);
  s=lvSkin(vec3f(way.run-t*.30,way.side,0.),t,fp);
  let m=s.slope;s.slope=to*m.x+cross(up,to)*m.y;
 }else{
  // The sea of the larger moon turns slowly round its axis.
  let w=t*.0055;let r=pos-LV_BALL[1].xyz;let c=cos(w);let n=sin(w);
  let q=vec3f(c*r.x+n*r.y,c*r.y-n*r.x,r.z);
  s=lvSkin(q*.72,t,fp*.72);let m=s.slope;s.slope=vec3f(c*m.x-n*m.y,c*m.y+n*m.x,m.z);
 }
 // The bank: what stands in the lava within a hand cools it, and the last line glows. Broken by noise, no straight cut.
 var bank=0.;let wide=.34;let px=clamp(wide/max(1.e-4,z*cam.r.w/1280.),2.,60.);
 for(var k=0;k<12;k++){
  let a=f32(k)*.5235988+.26;let r=select(1.,.45,(k&1)==1);
  let q=p+vec2i(vec2f(cos(a),sin(a))*px*r);let o=textureLoad(gb,q,0);
  if((o.w&4095u)==slot){continue;}
  let at=eye()+dist(q)*dir(q);let h=dot(at-pos,up);
  if(h>-.1 && distance(at,pos)<wide*2.2+h){bank+=select(.1,.16,r<1.);}
 }
 let ragged=lvNoise(pos*4.3)*.7+lvNoise(pos*11.)*.3;
 let edge=smoothstep(.25,.95,bank+(ragged-.5)*.9*smoothstep(0.,.25,bank));
 s.crust=max(s.crust,edge*.9);s.heat=mix(s.heat,.08+.6*ragged*ragged,edge);
 let slope=s.slope-up*dot(s.slope,up);
 let n=normalize(up-slope*.62*(1.-smoothstep(.12,.6,fp)));
 let key=room[1028];let k=max(0.,dot(n,key.xyz));let day=room[1029].rgb*key.w*sun;
 let nv=saturate(dot(n,v));let fres=pow(1.-nv,5.);
 // The game's orange: deep in the body, golden in the threads, never white.
 let pulse=.93+.07*sin(t*.7+dot(pos,vec3f(.31,.23,.27)));
 let body=mix(vec3f(.66,.098,.0028),vec3f(1.0,.31,.012),saturate(s.vein))*pulse*LV_GLOW;
 let rock=vec3f(.036,.021,.017)*(1.+.8*(ragged-.5));
 let red=vec3f(.72,.060,.002)*LV_GLOW;
 let crust=rock*(day*k+sky*.8+.12)+red*(s.heat*s.heat*.62+.018);
 let melt=body*(.90+.25*k)+(sky*.2+day*.05)*fres;
 var o:LvLook;
 o.light=mix(melt,crust,s.crust);o.n=n;o.rough=mix(.34,.82,s.crust);o.mirror=mix(.05,.012,s.crust)*(.3+fres);
 return o;
}
// What the lava gives to a place near it: the banks, plants, bodies.
fn lvBank(pos:vec3f,n:vec3f)->vec3f{
 let ball=lvBall(pos);let r=pos-LV_BALL[ball].xyz;let l=length(r);let up=r/max(l,.001);let h=l-LV_BALL[ball].w;
 if(h<-1.2 || h>7.){return vec3f(0.);}
 var sum=0.;
 if(ball==0){
  for(var i=0;i<LV_N;i++){
   let to=LV_AT[i].xyz+up*.25-pos;let d=dot(to,to);if(d>64.){continue;}
   let w=saturate((dot(n,to)/sqrt(d+.05)+.35)/1.35);let e=1.-d/64.;sum+=w*e*e/(1.+.55*d);
  }
 }else{sum=.5*exp(-max(0.,h)*.8)*saturate(.62-.7*dot(n,up));}
 let flick=.95+.05*sin(cam.now.w*1.9+pos.x*.7+pos.y*.5);
 return vec3f(1.,.20,.012)*sum*flick*LV_BANK;
}
// The foot of the bank: scorched and, right at the lava, glowing. Its line is broken, not the straight cut of two surfaces.
fn lvFoot(pos:vec3f)->vec2f{
 let ball=lvBall(pos);let h=distance(pos,LV_BALL[ball].xyz)-LV_BALL[ball].w;
 if(h<-.6 || h>.7){return vec2f(0.);}
 if(ball==0 && lvWay(pos,(pos-LV_BALL[0].xyz)/LV_BALL[0].w).far>5.5){return vec2f(0.);}
 let r=lvNoise(pos*4.3)*.65+lvNoise(pos*11.)*.35;
 return vec2f(1.-smoothstep(.02,.16+.42*r,h),1.-smoothstep(-.05,.01+.09*r*r,h));
}
