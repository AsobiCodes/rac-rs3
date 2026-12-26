// A whole sea standing in the world, seen through every pane and tube and from outside. Metres, x y z = the level's axes, z up. ocean.rs.
struct Sea{eye:vec4f,right:vec4f,up:vec4f,ahead:vec4f,size:vec4f,host:vec4f,light:vec4f,look:vec4f,gain:vec4f,shadow:vec4f,lamp:vec4f,air:vec4f}
// eye.w seconds; right.w, up.w jitter in pixels; ahead.w pixels per slope; size = width, height, share of the fog, reach in metres;
// host = near, far, level units per metre, number of rooms; light = side of the light map, its lowest metre, its height, 1 = the eye is dry;
// look = darker (0 to 1), beams, side of the box of flecks, reach of the machines; then the map's own response (present.wgsl).
@group(0) @binding(0) var<uniform> sea:Sea;
struct Room{a:vec4f,b:vec4f}   // tube: from, radius; to, 0 / ring: middle, radius there; floor, ceiling, slope, 1 / open water: corner, 0; corner, 2
@group(0) @binding(1) var<storage,read> rooms:array<Room>;
const extinction=vec3f(.1003,.0671,.0371);
fn view(p:vec3f)->vec3f{let q=p-sea.eye.xyz;return vec3f(dot(q,sea.right.xyz),dot(q,sea.up.xyz),dot(q,sea.ahead.xyz));}
fn clip(p:vec3f)->vec4f{
 let q=view(p);let h=sea.size.xy*.5;
 return vec4f(q.xy*sea.ahead.w/h+q.z*vec2f(sea.right.w,-sea.up.w)/h,.075,q.z);
}
fn ray(p:vec2f)->vec3f{
 let r=(p-sea.size.xy*.5-vec2f(sea.right.w,sea.up.w))*vec2f(1.,-1.)/sea.ahead.w;
 return sea.ahead.xyz+r.x*sea.right.xyz+r.y*sea.up.xyz;
}
fn ball(o:vec3f,d:vec3f,r:f32)->vec2f{
 let a=dot(d,d);let b=dot(o,d);let q=b*b-a*(dot(o,o)-r*r);
 if q<=0.{return vec2f(1e6,-1e6);}
 let s=sqrt(q);return vec2f(-b-s,-b+s)/a;
}
fn both(a:vec2f,b:vec2f)->vec2f{return vec2f(max(a.x,b.x),min(a.y,b.y));}
fn slab(o:f32,d:f32,lo:f32,hi:f32)->vec2f{
 if abs(d)<1e-5{return select(vec2f(1e6,-1e6),vec2f(-1e6,1e6),o>=lo && o<=hi);}
 let a=(lo-o)/d;let b=(hi-o)/d;return vec2f(min(a,b),max(a,b));
}
/// Where the ray is inside this room: from, to. Every room is convex.
fn span(m:Room,d:vec3f)->vec2f{
 let o=sea.eye.xyz-m.a.xyz;
 if m.b.w<.5{
   let axis=m.b.xyz-m.a.xyz;let l=max(length(axis),.001);let n=axis/l;let r=m.a.w;
   let p=ball(o,d,r);let q=ball(o-axis,d,r);
   var out=vec2f(min(p.x,q.x),max(p.y,q.y));
   let side=ball(o-n*dot(o,n),d-n*dot(d,n),r);
   let mid=both(side,slab(dot(o,n),dot(d,n),0.,l));
   if mid.y>mid.x{out=vec2f(min(out.x,mid.x),max(out.y,mid.y));}
   return out;
 }
 if m.b.w>1.5{
   let e=m.b.xyz-m.a.xyz;
   return both(both(slab(o.x,d.x,0.,e.x),slab(o.y,d.y,0.,e.y)),slab(o.z,d.z,0.,e.z));
 }
 let r=m.a.w+m.b.z*o.z;let s=m.b.z*d.z;
 let a=dot(d.xy,d.xy)-s*s;let b=dot(o.xy,d.xy)-r*s;let c=dot(o.xy,o.xy)-r*r;
 var wall=vec2f(-1e6,1e6);
 let q=b*b-a*c;
 if abs(a)<1e-6{if abs(b)>1e-6{let t=-c/(2.*b);wall=select(vec2f(t,1e6),vec2f(-1e6,t),b>0.);}}
 else if a>0.{if q<=0.{return vec2f(1e6,-1e6);}let k=sqrt(q);wall=vec2f(-b-k,-b+k)/a;}
 else if q>0.{let k=sqrt(q);let lo=(-b+k)/a;let hi=(-b-k)/a;wall=select(vec2f(-1e6,lo),vec2f(hi,1e6),s>0.);}
 return both(wall,slab(o.z,d.z,m.b.x,m.b.y));
}
/// The way out of all rooms together that hold the eye; `z` = the host's surface. The first room holds the eye: what stands in it needs no other.
fn leave(d:vec3f,z:f32)->f32{
 let n=min(u32(sea.host.w),24u);
 if n>0u{let own=span(rooms[0],d);if own.x<=.06 && own.y>=z{return own.y;}}
 var l:array<vec2f,24>;
 for(var i=0u;i<n;i++){l[i]=span(rooms[i],d);}
 var t=0.;
 for(var k=0;k<7;k++){
   let was=t;
   for(var i=0u;i<n;i++){if l[i].x<=t+.06 && l[i].y>t{t=l[i].y;}}
   if t==was{break;}
 }
 return t;
}
fn lightUV(p:vec3f)->vec2f{return p.xy+p.z*vec2f(.57,.23);}
/// Daylight by height, as beside the halls wherever the eye is.
fn daylight(z:f32)->f32{return smoothstep(-2.3,6.6,z-sea.eye.z+.8);}

// ---- 1. the host's picture as the sea's first depth; how far the dry room reaches, how far the water
@group(0) @binding(2) var hostDepth:texture_depth_2d;
@vertex fn whole(@builtin(vertex_index) n:u32)->@builtin(position) vec4f{return vec4f(f32(n&1u)*4.-1.,f32(n&2u)*2.-1.,0.,1.);}
struct Seed{@location(0) colour:vec4f,@location(1) way:vec4f,@builtin(frag_depth) z:f32}
@fragment fn seed(@builtin(position) p:vec4f)->Seed{
 let d=ray(p.xy);let inverse=textureLoad(hostDepth,vec2i(p.xy),0);
 var z=1e6;
 if inverse>0.{z=sea.host.x*sea.host.y/((inverse*(sea.host.y-sea.host.x)+sea.host.x)*sea.host.z);}
 var way=vec2f(0.,1e6);
 if sea.light.w>.5{way.x=leave(d,z);}
 else if sea.host.w>.5{way.y=leave(d,1e9);}
 let dry=z<=way.x+.02;
 return Seed(vec4f(0.),vec4f(way,0.,0.),select(min(.075/max(z,.0751),.999),1.,dry));
}

// ---- 2. what is behind it is not drawn
struct Item{a:vec4f,b:vec4f,c:vec4f,p:vec4f,centre:vec4f,ids:vec4f,anim:vec4f,lod:vec4f}
struct Draw{count:u32,instances:atomic<u32>,first:u32,base:i32,start:u32}
@group(0) @binding(3) var<storage,read> source:array<Item>;
@group(0) @binding(4) var<storage,read_write> args:array<Draw>;
@group(0) @binding(5) var<storage,read_write> emit:array<Item>;
@group(0) @binding(6) var<storage,read> live:array<Item>;
@group(0) @binding(7) var depth:texture_depth_2d;
@group(0) @binding(8) var<storage,read_write> tiles:array<f32>;
var<workgroup> bound:array<f32,64>;
@compute @workgroup_size(8,8) fn grid(@builtin(workgroup_id) g:vec3u,@builtin(local_invocation_id) l:vec3u,@builtin(local_invocation_index) k:u32){
 let p=vec2i(16u*g.xy+2u*l.xy);let e=vec2i(sea.size.xy)-1;
 bound[k]=min(min(textureLoad(depth,min(p,e),0),textureLoad(depth,min(p+vec2i(1,0),e),0)),min(textureLoad(depth,min(p+vec2i(0,1),e),0),textureLoad(depth,min(p+1,e),0)));
 workgroupBarrier();
 for(var s=32u;s>0u;s>>=1u){if k<s{bound[k]=min(bound[k],bound[k+s]);}workgroupBarrier();}
 if k==0u{tiles[g.y*320u+g.x]=.075/max(bound[0],1e-6);}
}
@compute @workgroup_size(64) fn choose(@builtin(global_invocation_id) id:vec3u){
 if id.x>=arrayLength(&source){return;}
 var m=source[id.x];let t=sea.eye.w;let mode=m.c.w;let fish=mode>=3.;
 if fish{
   // Round its home, up and down a little.
   let home=m.centre.xyz;let own=m.p.xyz-home;
   let radius=max(.75,length(own.xy));
   let turn=select(-1.,1.,dot(m.a.xy,vec2f(-own.y,own.x))>=0.);
   let speed=select(.57,.43,mode>=5.)*(1.+.08*sin(m.anim.z));
   let angle=t*(speed*turn/radius);let axis=vec2f(cos(angle),sin(angle));
   let off=vec2f(dot(vec2f(axis.x,-axis.y),own.xy),dot(axis.yx,own.xy))/radius;
   let wave=m.anim.y+t*.59;
   let change=.25*(sin(wave)-sin(m.anim.y));let swim=.18*(sin(wave+.87)-sin(m.anim.y+.87));
   let along=vec2f(-off.y,off.x)*turn;
   m.p=vec4f(home+vec3f(off*(radius+change),own.z+swim),m.p.w);
   let f=normalize(vec3f(along*speed+off*(.1475*cos(wave)),.1062*cos(wave+.87)));
   m.a=vec4f(f,m.a.w);m.b=vec4f(normalize(cross(vec3f(0.,0.,1.),f)),m.b.w);m.c=vec4f(cross(f,m.b.xyz),mode);
 }
 let pos=m.p.xyz+select(m.centre.xyz,vec3f(0.),fish);
 let r=m.p.w*select(1.04,1.5,fish);let q=view(pos);let h=sea.size.xy*.5;let f=sea.ahead.w;
 // Machines (anim.w = 1) are seen further than the reef.
 if q.z+r<.08 || q.z-r>=select(sea.size.w,sea.look.w,!fish && m.anim.w>.5) || abs(q.x)>(h.x/f)*q.z+1.3*r || abs(q.y)>(h.y/f)*q.z+1.2*r{return;}
 let extent=2.*r*f/max(.1,q.z);
 if q.z>r*1.02 && extent<175.{
   let pix=h+vec2f(sea.right.w,sea.up.w)+vec2f(1.,-1.)*q.xy*f/q.z;
   let w=1.38*f*r/(q.z-r)+2.;let e=vec2i((sea.size.xy-1.)/16.);
   let lo=clamp(vec2i((pix-w)/16.),vec2i(0),e);let hi=clamp(vec2i((pix+w)/16.),vec2i(0),e);
   var open=false;
   for(var y=lo.y;y<=hi.y && !open;y++){for(var x=lo.x;x<=hi.x;x++){if tiles[320*y+x]>q.z-r{open=true;break;}}}
   if !open{return;}
 }
 let level=select(select(2,1,extent>m.lod.y*select(2.27,2.4,fish)),0,extent>m.lod.x*select(1.93,2.4,fish));
 let k=u32(m.ids[level]);
 emit[args[k].start+atomicAdd(&args[k].instances,1u)]=m;
}

// ---- 3. bed, rocks, plants, fish
@group(0) @binding(9) var way:texture_2d<f32>;
@group(0) @binding(10) var atlas:texture_2d<f32>;
@group(0) @binding(11) var relief:texture_2d<f32>;
@group(0) @binding(12) var rock:texture_2d_array<f32>;
@group(0) @binding(13) var lin:sampler;
@group(0) @binding(14) var page:texture_2d_array<f32>;
@group(0) @binding(15) var pageRelief:texture_2d_array<f32>;
struct V{@location(0) p:vec4f,@location(1) n:vec4f,@location(2) c:vec4f,@location(3) uv:vec4f}
struct Out{@builtin(position) clip:vec4f,@location(0) pos:vec3f,@location(1) normal:vec3f,@location(2) colour:vec4f,@location(3) uv:vec4f}
@vertex fn body(v:V,@builtin(instance_index) index:u32)->Out{
 let m=live[index];var turn=mat3x3f(m.a.xyz,m.b.xyz,m.c.xyz);
 let t=sea.eye.w;let phase=m.b.w;let mode=m.c.w;var p=v.p.xyz;
 if v.p.w==3.{
   // A picture of the whole plant that turns to the eye.
   let to=sea.eye.xyz-m.p.xyz;let side=normalize(cross(m.c.xyz,to)+vec3f(1e-5,0.,0.));
   turn=mat3x3f(side,normalize(cross(m.c.xyz,side)),m.c.xyz);
 }
 if mode==1.{p.x+=.094*pow(max(p.z,0.),1.55)*sin(p.z*4.+phase+t*2.7+p.y*3.7);}
 if mode==2.{p.x+=.115*p.z*v.uv.z*sin(t*.8+v.uv.w+phase);}
 if mode==2.5{
   // Tall kelp: the whole rope leans in the slow swell, each blade by its own weight.
   let up=max(p.z,0.);let lean=.55*(1.-exp(-up*.06));
   p+=vec3f(lean*sin(t*.42+phase+up*.11),lean*.7*sin(t*.33+phase*1.7+up*.09),0.);
   let own=v.uv.z*v.uv.z;
   p+=vec3f(.16*own*sin(t*.9+v.uv.w+up*.7),.16*own*cos(t*.77+v.uv.w*1.3),.13*own*sin(t*1.1+v.uv.w));
 }
 if mode==3.{p.y+=.15*sin(8.*t+phase+p.x*8.)*max(0.,-p.x);}
 if mode==4.{p.y+=.033*v.uv.z*sin(18.85*t+phase-2.7*v.uv.z);p.z+=.011*v.uv.w*sin(18.85*t+phase);}
 if mode==5.{p.z+=.19*sin(4.*abs(p.y)-t*2.)*abs(p.y);}
 let pos=turn*p*m.a.w+m.p.xyz;
 return Out(clip(pos),pos,turn*v.n.xyz,vec4f(v.c.xyz,v.n.w),vec4f(v.uv.xy,v.c.w,v.p.w));
}
/// In front of the water: inside the room of the eye, or beyond its end.
fn dry(p:vec4f)->bool{let w=textureLoad(way,vec2i(p.xy),0).xy;let z=.075/max(p.z,1e-6);return z<w.x || z>w.y;}
fn lit(v:Out,kind:f32,n0:vec3f,c0:vec3f,glow:f32)->vec4f{
 var n=n0;var colour=c0;let p=v.pos;
 let V=normalize(sea.eye.xyz-p);let L=normalize(vec3f(-.57,-.23,1.));
 if dot(n,V)<0.{n=-n;}
 if kind==2.{
   let point=vec2f(p.x+p.y*.39,p.z+p.y*.69);
   // The side of a rock is painted along the wall it is, not through it: two views of the picture, blended where they meet.
   let w=abs(n.xy);let turned=smoothstep(.36,.64,w.x/max(w.x+w.y,.001));let top=smoothstep(.35,.91,n.z);
   let u=mix(vec2f(p.x+p.y*.39,p.z),p.xy,top);let u2=mix(vec2f(p.y-p.x*.39,p.z)+vec2f(.37,.11),p.xy,top);
   // The size of a pixel on the slope against the picture's: no stripes from any height.
   let far=clamp(log2(max(distance(sea.eye.xyz,p)*1024.*.5/(sea.ahead.w*max(.12,abs(dot(n,V)))),1.)),0.,6.);
   var a=vec3f(0.);var b=vec3f(0.);
   if turned<.999{a+=(1.-turned)*textureSampleLevel(rock,lin,u*.37,0,1.+far).rgb;b+=(1.-turned)*textureSampleLevel(rock,lin,u*.75,1,.7+far).rgb;}
   if turned>.001{a+=turned*textureSampleLevel(rock,lin,u2*.37,0,1.+far).rgb;b+=turned*textureSampleLevel(rock,lin,u2*.75,1,.7+far).rgb;}
   let sand=textureSampleLevel(rock,lin,u*.52,2,1.+far).rgb;
   n=normalize(n+.64*(b-vec3f(.5,.5,.92)));
   let s=textureSampleLevel(rock,lin,point*.093,0,0.).rgb;
   colour=mix(mix(a,s,.54)*vec3f(.58,.65,.82),sand*.65,smoothstep(.27,.75,v.uv.z));
   colour*=.83+.18*clamp(n.z,0.,1.);
 }
 let hemi=clamp(.5+.5*n.z,0.,1.);let spec=pow(max(0.,dot(n,normalize(V+L))),27.);
 let rim=pow(1.-clamp(dot(n,V),0.,1.),3.);
 let light=.44+.26*hemi+.47*max(0.,dot(n,L));
 return vec4f(colour*(vec3f(.64,.86,1.)*light+glow*1.15)+vec3f(.36,.79,.9)*(.105*spec+.059*rim),1.);
}
@fragment fn solid(v:Out)->@location(0) vec4f{
 if dry(v.clip){discard;}
 let kind=round(v.uv.w);let c=lit(v,kind,normalize(v.normal),v.colour.rgb,v.colour.w);
 // Coverage .9 to .6 = a machine and how far this is a lamp of it (compose).
 return vec4f(c.rgb,select(1.,.9-.3*smoothstep(.2,.5,v.colour.w),kind==6.));
}
@fragment fn cut(v:Out)->@location(0) vec4f{
 let own=v.uv.w>4.;let k=u32(max(v.uv.z,0.)+.5);
 let gx=dpdx(v.uv.xy);let gy=dpdy(v.uv.xy);
 var a:vec4f;var b:vec4f;
 if own{a=textureSampleGrad(page,lin,v.uv.xy,k,gx,gy);b=textureSampleGrad(pageRelief,lin,v.uv.xy,k,gx,gy);}
 else{a=textureSampleLevel(atlas,lin,v.uv.xy,0.);b=textureSampleLevel(relief,lin,v.uv.xy,0.);}
 if a.a<.42 || dry(v.clip){discard;}
 let to=sea.eye.xyz-v.pos;
 if own{
   var n=normalize(v.normal);n*=select(-1.,1.,dot(to,n)>=0.);
   let side=normalize(cross(vec3f(0.,0.,1.),n)+vec3f(1e-4,0.,0.));
   n=normalize(n+1.3*((b.x-.5)*side+(b.y-.5)*cross(n,side)));
   // Light comes through a leaf from behind.
   let through=.30*max(0.,dot(-n,normalize(vec3f(-.57,-.23,1.))));
   return lit(v,5.,n,a.rgb*v.colour.rgb,(b.a+v.colour.w)*.44+through);
 }
 let n=normalize(v.normal*sign(dot(to,v.normal))*.48+vec3f(b.x-.5,-.35,b.y-.5));
 let l=.55+.19*n.z+.38*max(0.,dot(n,vec3f(-.49,-.19,.85)));
 return vec4f(a.rgb*(vec3f(.73,.92,1.04)*l+.56*b.a),1.);
}

// ---- 4. flecks in the water, always round the eye
@group(0) @binding(16) var<storage,read> fleck:array<vec4f>;
struct Sprite{@builtin(position) clip:vec4f,@location(0) q:vec2f,@location(1) k:f32}
@vertex fn mote(@builtin(vertex_index) n:u32,@builtin(instance_index) i:u32)->Sprite{
 let q=array<vec2f,6>(vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(1.,1.),vec2f(-1.,-1.),vec2f(1.,1.),vec2f(-1.,1.))[n];
 let a=fleck[i];let t=sea.eye.w;let side=sea.look.z;
 var p=a.xyz*side+vec3f(.34*sin(.31*t+a.y*40.),.16*cos(a.x*40.-.41*t),.32*sin(a.x*40.+.24*t)-.02*t);
 let own=(fract((p-sea.eye.xyz)/side+.5)-.5)*side;p=sea.eye.xyz+own;
 let edge=smoothstep(.5,.36,length(own)/side)*smoothstep(.4,1.1,length(own));
 return Sprite(clip(p+(sea.right.xyz*q.x+sea.up.xyz*q.y)*a.w*1.88),q,edge);
}
@fragment fn moteLight(v:Sprite)->@location(0) vec4f{
 if dry(v.clip){discard;}
 return vec4f(vec3f(.81,.98,1.),.69*max(0.,1.-length(v.q))*v.k);
}

// ---- 5. light in the water
@group(0) @binding(17) var field:texture_2d<f32>;
@group(0) @binding(18) var beamOut:texture_storage_2d<rgba16float,write>;
@group(0) @binding(19) var beam:texture_2d<f32>;
@group(0) @binding(20) var volumeOut:texture_storage_2d<rgba16float,write>;
@group(0) @binding(21) var volume:texture_2d<f32>;
fn far(p:vec2i)->f32{return min(sea.size.w,.075/max(1e-6,textureLoad(depth,clamp(p,vec2i(0),vec2i(sea.size.xy)-1),0)));}
fn sunny(p:vec3f)->f32{
 let h=textureSampleLevel(field,lin,lightUV(p)/sea.light.x+.5,0.).r*sea.light.z+sea.light.y;
 return smoothstep(-.4,.15,p.z-h);
}
fn haze(z:f32)->vec3f{
 let deep=mix(vec3f(1.),vec3f(.30,.42,.50),sea.look.x);
 return mix(vec3f(.003,.063,.215),vec3f(.021,.356,.78),smoothstep(-.12,.34,z))*deep;
}
@compute @workgroup_size(8,8) fn beams(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy);let d=ray(vec2f(p*2)+1.);let w=textureLoad(way,min(p*2,vec2i(sea.size.xy)-1),0).xy;
 let end=min(far(p*2),w.y);let len=max(0.,end-w.x);
 if len<.01{textureStore(beamOut,p,vec4f(0.));return;}
 let t=sea.eye.w;let j=.43+.027*textureLoad(field,p%vec2i(1024),0).a;
 var light=0.;
 // In the open water the shafts are looked for near the eye only: far away they are finer than the steps and came out as clouds.
 let most=select(38./length(d),1e6,sea.light.w>.5);let near=min(len,most);
 for(var i=0;i<4;i++){
   let q=sea.eye.xyz+d*(w.x+near*(f32(i)+j)*.25);let st=lightUV(q);
   let broad=textureSampleLevel(field,lin,st*vec2f(.029,.013)+t*vec2f(.004,-.002),0.).g;
   let thin=textureSampleLevel(field,lin,st*vec2f(.023,.011)-t*vec2f(.006,.003),0.).b;
   let k=smoothstep(.35,.76,broad)*(.37+.96*smoothstep(.29,.7,thin));
   light+=sunny(q)*(.11+1.48*k)*daylight(q.z);
 }
 textureStore(beamOut,p,vec4f(light*.25*sea.look.y,len*length(d)*sea.size.z,d.z,end));
}
@compute @workgroup_size(8,8) fn scatter(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy);let s=textureLoad(beam,p,0);
 if s.y==0.{textureStore(volumeOut,p,vec4f(0.));return;}
 let d=normalize(ray(vec2f(p*2)+1.));
 let mu=dot(d,normalize(vec3f(-.57,-.23,1.)));let g=.43;
 let phase=(1.-g*g)*inverseSqrt(pow(1.+g*g-2.*g*mu,3.));
 let rgb=(1.-exp(-extinction*s.y))*(haze(s.z)*(.85+.24*phase)+vec3f(.51,.68,.78)*s.x*.68*mix(1.,.6,sea.look.x));
 textureStore(volumeOut,p,vec4f(rgb,s.y));
}

// ---- 6. together: rgb linear, a = 1 only where water lies before the surface
@group(0) @binding(22) var opaque:texture_2d<f32>;
@group(0) @binding(23) var lens:texture_2d<f32>;
@group(0) @binding(24) var hostLight:texture_2d<f32>;
@group(0) @binding(25) var waterOut:texture_storage_2d<rgba16float,write>;
fn response(c:vec3f)->vec3f{
 let luma=vec3f(.2126,.7152,.0722);let light=max(.00001,dot(c,luma));let t=smoothstep(.15,.80,light);
 let base=c*sea.gain.rgb*pow(light/.18,sea.gain.w-1.)+sea.shadow.rgb*(1.-smoothstep(.0,.24,light));
 return mix(vec3f(dot(base,luma)),base,mix(sea.shadow.w,sea.lamp.w,t))*mix(vec3f(1.),sea.lamp.rgb,t);
}
@compute @workgroup_size(8,8) fn compose(@builtin(global_invocation_id) id:vec3u){
 let p=vec2i(id.xy);
 if any(p>=vec2i(sea.size.xy)){return;}
 let raw=textureLoad(depth,p,0);
 if raw>=.9995{textureStore(waterOut,p,vec4f(0.));return;}
 let w=textureLoad(way,p,0).xy;let d=ray(vec2f(p)+.5);let z=far(p);let hit=sea.eye.xyz+d*z;
 let c=textureLoad(opaque,p,0);let host=textureLoad(hostLight,p,0);let metres=max(0.,min(z,w.y)-w.x)*length(d);
 let q=lightUV(hit);let t=sea.eye.w;
 let du=sea.eye.xyz+ray(vec2f(p)+vec2f(1.5,.5))*far(p+vec2i(1,0))-hit;
 let dv=sea.eye.xyz+ray(vec2f(p)+vec2f(.5,1.5))*far(p+vec2i(0,1))-hit;
 let n=abs(normalize(cross(du,dv)+vec3f(0.,0.,1e-9)).z);
 let machine=c.a>.5 && c.a<.95;
 // The net of light, taken from the size that fits the pixel.
 let texels=max(length(du),length(dv))*2048.;
 let a=textureSampleLevel(lens,lin,q*.163+vec2f(.052,.029)*t,clamp(log2(max(texels*.163,1.)),0.,8.)).x;
 let b=textureSampleLevel(lens,lin,q*.235+vec2f(-.061,.052)*t,clamp(log2(max(texels*.235,1.)),0.,8.)).y;
 let waves=min(a*b*20.,2.64)*(.25+.75*n)*(.27+.73*sunny(hit));
 let m=metres*sea.size.z;
 let fog=textureSampleLevel(volume,lin,(vec2f(p)+.5)/sea.size.xy,0.);
 var glow=fog.rgb;
 if abs(fog.w-m)>1.2{
   // From the nearest depth among the four samples of the half picture.
   let t0=p/2;let side=(p%vec2i(2))*2-1;let e=vec2i(textureDimensions(volume))-1;
   var best=textureLoad(volume,min(t0,e),0);
   for(var k=1;k<4;k++){
     let probe=textureLoad(volume,clamp(t0+side*vec2i(k&1,k>>1u),vec2i(0),e),0);
     if abs(probe.w-m)<abs(best.w-m){best=probe;}
   }
   let share=1.-exp(-extinction*m);
   glow=select(share*haze(d.z),best.rgb*share/max(vec3f(.0001),1.-exp(-extinction*best.w)),best.w>.06);
 }
 glow*=vec3f(.67,.89,1.);
 let through=exp(-extinction*m*1.54);
 let ripple=.92+.29*waves;let soft=.95+.12*waves;
 if c.a<.5 && raw>.0752/sea.size.w{
   // The game's own surface in the water.
   let k=mix(1.,soft,smoothstep(.2,1.5,metres));
   let seen=max(host.rgb,vec3f(0.))*k*k*through+c.rgb*c.rgb;
   var mapped=response(seen+glow);
   // The map's grey over far things ends where the water begins, without a seam.
   let units=z*sea.host.z;
   mapped=mix(mapped,sea.air.rgb,(1.-exp(-sea.air.w*max(0.,units-3.)))*exp(-1.3*metres));
   textureStore(waterOut,p,vec4f(mix(seen+glow,mapped,clamp(host.a,0.,1.)),1.));
   return;
 }
 if machine{
   // The big machines are what one looks at out there: the water between takes little of them up to about 40 m, all of it at 60.
   // Their lamps shine through it.
   let lamp=smoothstep(.88,.62,c.a);let away=max(0.,.075/raw-w.x)*length(d)*sea.size.z;let k=mix(.28,1.,smoothstep(30.,62.,away));let own=away*k;
   let veil=glow*(1.-exp(-extinction*own))/max(vec3f(.0001),1.-exp(-extinction*m));
   let body=c.rgb*1.14*mix(1.,ripple,.7);
   let light=pow(c.rgb,vec3f(2.4))*lamp*1.5*exp(-extinction*own*.8);
   textureStore(waterOut,p,vec4f(response(body*body*exp(-extinction*own*1.54)+veil+light),1.));
   return;
 }
 var base=c.rgb*mix(1.14,1.16,step(z,6.86))*ripple;
 if c.a<.5{base=vec3f(.014,.22,.52)*mix(1.,.5,sea.look.x)+c.rgb;}
 textureStore(waterOut,p,vec4f(response(base*base*through+glow),1.));
}

// ---- 7. only wet pixels go into the host's picture, with their true depth
@group(0) @binding(26) var water:texture_2d<f32>;
struct Wet{@location(0) colour:vec4f,@builtin(frag_depth) z:f32}
@fragment fn lay(@builtin(position) at:vec4f)->Wet{
 let p=vec2i(at.xy);let c=textureLoad(water,p,0);
 if c.a<.5{discard;}
 var rgb=c.rgb;let e=vec2i(sea.size.xy)-1;
 if textureLoad(opaque,p,0).a>.5{
   // A little calm for edges the host's own smoothing never saw.
   let x=textureLoad(water,min(p+vec2i(1,0),e),0);let y=textureLoad(water,min(p+vec2i(0,1),e),0);
   let k=smoothstep(.04,.44,length(sqrt(rgb)-sqrt(x.rgb))*x.a+length(sqrt(rgb)-sqrt(y.rgb))*y.a);
   if k>.01{
     let l=textureLoad(water,max(p-vec2i(1,0),vec2i(0)),0);let u=textureLoad(water,max(p-vec2i(0,1),vec2i(0)),0);
     let n=x.a+y.a+l.a+u.a;
     if n>0.{rgb=mix(rgb,(x.rgb*x.a+y.rgb*y.a+l.rgb*l.a+u.rgb*u.a)/n,k*.36);}
   }
 }
 // A machine beyond the reach of the reef keeps its own depth.
 let cover=textureLoad(opaque,p,0).a;let own=min(sea.look.w,.075/max(1e-6,textureLoad(depth,p,0)));
 let z=min(select(far(p),own,cover>.5 && cover<.95)*sea.host.z,sea.host.y*.985);
 return Wet(vec4f(rgb,0.),clamp(sea.host.x*(sea.host.y-z)/((sea.host.y-sea.host.x)*z),1e-6,1.));
}

// ---- 8. the panes of the dry rooms: thin clear glass, seen from both sides, laid over what stands behind it
struct Pane{@builtin(position) clip:vec4f,@location(0) pos:vec3f,@location(1) normal:vec3f,@location(2) at:vec2f}
/// a = place, metres to the rim; b = normal, metres along the pane. The depth is the host's.
@vertex fn pane(@location(0) a:vec4f,@location(1) b:vec4f)->Pane{
 var c=clip(a.xyz);
 c.z=sea.host.x*(sea.host.y/sea.host.z-c.w)/(sea.host.y-sea.host.x);
 return Pane(c,a.xyz,b.xyz,vec2f(a.w,b.w));
}
@fragment fn paneLight(v:Pane)->@location(0) vec4f{
 let to=sea.eye.xyz-v.pos;let away=length(to);let V=to/away;
 var n=normalize(v.normal);let turned=dot(n,V)<0.;if turned{n=-n;}
 // Glass is never quite flat: a slow wave in it moves the reflections a little.
 let chart=vec2f(v.at.y,v.pos.z+v.pos.y*.31);
 let wave=textureSample(field,lin,chart*.061).gb-.5;
 let r=reflect(-V,normalize(n+vec3f(wave.x,wave.y,wave.x-wave.y)*.035));
 let c=clamp(dot(n,V),0.,1.);let fres=mix(.040,.022,sea.light.w)+.70*pow(1.-c,5.);
 let day=normalize(vec3f(-.57,-.23,1.));
 let film=textureSample(field,lin,chart*vec2f(.83,.31)).b;
 let smudge=smoothstep(.56,.80,film)*(.04+.96*smoothstep(.40,.04,v.at.x));
 var env:vec3f;var spark=0.;
 if sea.light.w>.5{
   // The room itself: dim, a row of turquoise lamps round it, a little daylight from the upper panes.
   let turn=.5+.5*cos(atan2(r.y,r.x)*12.);
   env=vec3f(.010,.022,.032)+vec3f(.02,.34,.36)*exp(-90.*(r.z+.10)*(r.z+.10))*pow(turn,5.)+vec3f(.10,.24,.34)*smoothstep(.25,.95,r.z);
 }else{
   // The water: bright above, deep below, the net of the surface where it looks up.
   let up=max(r.z,.12);
   let net=textureSampleLevel(lens,lin,r.xy/up*.21+sea.eye.w*vec2f(.009,.006),3.).x;
   env=haze(r.z)*(.55+.45*smoothstep(-.1,.6,r.z))+vec3f(.34,.62,.72)*net*smoothstep(.1,.6,r.z)*1.3;
   spark=pow(max(0.,dot(r,day)),90.);
 }
 // A dark seal at the frame, a bright cut edge beside it.
 let soft=fwidth(v.at.x)+.004;
 let seal=1.-smoothstep(.045-soft,.045+soft,v.at.x);
 let cut=smoothstep(.045,.06+soft,v.at.x)*(1.-smoothstep(.075,.10+soft,v.at.x));
 let cover=clamp(.055+fres+.05*smudge+.62*seal,0.,1.);
 var rgb=vec3f(.004,.030,.042)*.8+env*fres+vec3f(.45,.70,.78)*spark*.5+vec3f(.030,.052,.060)*smudge+vec3f(.05,.11,.13)*cut;
 var k=1.;
 if sea.light.w<.5{k=exp(-.055*away*sea.size.z);}
 return vec4f(rgb*(1.-.85*seal)*k,cover*k);
}
