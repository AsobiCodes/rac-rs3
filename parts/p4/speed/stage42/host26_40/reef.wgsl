// Gate14 local metres. Right X, forward Y and up Z.
struct Item { a:vec4f,b:vec4f,c:vec4f,p:vec4f,center:vec4f,ids:vec4f,anim:vec4f,lod:vec4f };
struct Draw { count:u32, instances:atomic<u32>, first:u32, base:i32, start:u32 };
@group(0) @binding(0) var<uniform> lensView:array<vec4f,6>;
@group(0) @binding(1) var<storage,read> source:array<Item>;
@group(0) @binding(2) var<storage,read_write> args:array<Draw>;
@group(0) @binding(3) var<storage,read_write> emit:array<Item>;
@group(0) @binding(4) var<storage,read> live:array<Item>;
@group(0) @binding(5) var station:texture_2d<f32>;
@group(0) @binding(6) var atlas:texture_2d<f32>;
@group(0) @binding(7) var relief:texture_2d<f32>;
@group(0) @binding(8) var rock:texture_2d_array<f32>;
@group(0) @binding(9) var lin:sampler;
@group(0) @binding(10) var depth:texture_depth_2d;
@group(0) @binding(11) var<storage,read_write> tiles:array<f32>;
@group(0) @binding(12) var<storage,read> fleck:array<vec4f>;
fn view(p:vec3f)->vec3f {let q=p-lensView[1].xyz;return vec3f(dot(q,lensView[2].xyz),dot(q,lensView[3].xyz),dot(q,lensView[4].xyz));}
fn clip(p:vec3f)->vec4f {let q=view(p);return vec4f(q.xy*vec2f(lensView[0].z/1280.,lensView[0].z/720.)+q.z*vec2f(lensView[1].w/1280.,-lensView[2].w/720.),lensView[0].w,q.z);}
fn ray(p:vec2f)->vec3f {let r=(p-vec2f(1280,720)-vec2f(lensView[1].w,lensView[2].w))*vec2f(1,-1)/lensView[0].z;return lensView[4].xyz+r.x*lensView[2].xyz+r.y*lensView[3].xyz;}
var<workgroup> bound:array<f32,64>;
@compute @workgroup_size(8,8)
fn tiles_cs(@builtin(workgroup_id) g:vec3u,@builtin(local_invocation_id) l:vec3u,@builtin(local_invocation_index) k:u32){
 let tile=g.y*160u+g.x;
 if k==0u && tile<arrayLength(&args){atomicStore(&args[tile].instances,0u);}
 let p=vec2i((16u*g.xy+2u*l.xy));let d=min(min(textureLoad(depth,p,0),textureLoad(depth,p+vec2i(1,0),0)),min(textureLoad(depth,p+vec2i(0,1),0),textureLoad(depth,p+vec2i(1,1),0)));
 bound[k]=d;workgroupBarrier();
 for(var s=32u;s>0u;s=s>>1u){if k<s{bound[k]=min(bound[k],bound[k+s]);} workgroupBarrier();}
 if k==0u{tiles[g.y*160u+g.x]=.075/max(bound[0],.0001);}
}
@compute @workgroup_size(64)
fn cull(@builtin(global_invocation_id) gid:vec3u){
 let i=gid.x;if i>=arrayLength(&source){return;}
 var m=source[i];let t=lensView[0].x;let mode=m.c.w;
 if mode>=3. {
   var f=vec3f(1,0,0);
   if lensView[5].x<0. {
     let radius=max(.75,length(m.p.xy));
     let turn=select(-1.,1.,dot(m.a.xy,vec2f(-m.p.y,m.p.x))>=0.);
     let speed=select(.57,.43,mode>=5.)*(1.+.08*sin(m.anim.z));
     let angle=t*(speed*turn/radius);
     let axis=vec2f(cos(angle),sin(angle));
     let off=vec2f(dot(vec2f(axis.x,-axis.y),m.p.xy),dot(axis.yx,m.p.xy))/radius;
     let wave=m.anim.y+t*.59;
     let change=.25*(sin(wave)-sin(m.anim.y));
     let swim=.18*(sin(wave+.87)-sin(m.anim.y+.87));
     let tangent=vec2f(-off.y,off.x)*turn;
     m.p=vec4f(off*(radius+change),m.p.z+swim,m.p.w);
     f=normalize(vec3f(tangent*speed+off*(.1475*cos(wave)),.1062*cos(wave+.87)));
   }else if mode<5. {
     let w=m.anim.y+1.21*t;let a=m.anim.z;
     m.p+=vec4f(m.anim.x*t,.79*(sin(w)-sin(m.anim.y)),.39*(sin(w+.66)-sin(m.anim.y+.66))+.03*(sin(a+4*t)-sin(a)),0.);
     f=normalize(vec3f(m.anim.x,.956*cos(w),.47*cos(w+.66)+.12*cos(a+t*4)));
   }else{
     let a=m.b.w+.31*t;m.p+=vec4f(.47*t,0.,.96*(sin(a)-sin(m.b.w)),0.);
     f=normalize(vec3f(1,.32,-.13+.22*cos(a)));
   }
   m.a=vec4f(f,m.a.w);m.b=vec4f(normalize(cross(vec3f(0,0,1),f)),m.b.w);
   m.c=vec4f(cross(f,m.b.xyz),mode);
 }
 let pos=m.p.xyz+select(m.center.xyz,vec3f(0),mode>=3.);
 let r=m.p.w*select(1.,1.5,mode>=3.);let q=view(pos);
 if q.z+r<.08 || abs(q.x)>(1280./lensView[0].z)*q.z+1.17*r || abs(q.y)>(720./lensView[0].z)*q.z+1.06*r{return;}
 if lensView[5].x<0. && q.z-r>=40.{return;}
 let extent=2.*r*lensView[0].z/max(.1,q.z);
 if q.z>r && extent<175. {
    let pix=vec2f(1280.,720.)+vec2f(lensView[1].w,lensView[2].w)+vec2f(1,-1)*q.xy*lensView[0].z/q.z;
    let h=1.38*lensView[0].z*r/(q.z-r)+2.;
    let lo=clamp(vec2i((pix-h)/16.),vec2i(0),vec2i(159,89));
    let hi=clamp(vec2i((pix+h)/16.),vec2i(0),vec2i(159,89));
    var visible=false;
    for(var y=lo.y;y<=hi.y && !visible;y++){
      for(var x=lo.x;x<=hi.x;x++){if tiles[160*y+x]>q.z-r{visible=true;break;}}
    }
    if !visible{return;}
 }
 let level=select(select(2,1,extent>m.lod.y*lensView[0].y*select(2.27,2.4,mode>=3.)),0,extent>m.lod.x*lensView[0].y*select(1.93,2.4,mode>=3.));
 let id=u32(m.ids[level]);
 let dst=args[id].start+atomicAdd(&args[id].instances,1u);
 emit[dst].a=m.a;emit[dst].b=m.b;emit[dst].c=m.c;emit[dst].p=m.p;
}
struct V { @location(0) p:vec4f,@location(1) n:vec4f,@location(2) c:vec4f,@location(3) uv:vec4f };
struct Out { @builtin(position) clip:vec4f,@location(0) pos:vec3f,@location(1) normal:vec3f,@location(2) color:vec4f,@location(3) uv:vec4f };
@vertex fn station_v(v:V)->Out {
 return Out(clip(v.p.xyz),v.p.xyz,v.n.xyz,vec4f(v.c.xyz,v.n.w),vec4f(v.uv.xy,v.c.w,0));
}
@fragment fn station_f(v:Out)->@location(0) vec4f {
 let tag=floor(v.uv.z+.5);let base=vec2f(tag%16.,floor(tag/16.));
 let a=textureSampleLevel(station,lin,(base+fract(v.uv.xy)*.996+.002)/16.,0.);
 if a.a<.42{discard;}
 let n=normalize(v.normal);let u=abs(dot(n,normalize(vec3f(-.2,-.4,.87))));
 let spec=pow(abs(dot(n,normalize(-v.pos+vec3f(-2.,0,4.)))),14.);
 let light=vec3f(.26,.46,.66)*(.55+.6*u)+.1*spec;
 let delta=v.pos.x-.765-.222*v.pos.z;
 let lane=exp(-delta*delta*37.-4.7*pow(abs(v.pos.y-2.44-.38*v.pos.z),2.));
 let c=a.rgb*light*vec3f(.84,.9,.83)+a.rgb*max(0.,v.color.w)*.33+pow(a.b,3.)*vec3f(.006,.069,.089)+.51*vec3f(.84,1.,1.)*a.b*lane;
 return vec4f(c,1);
}
@vertex fn vertex(v:V,@builtin(instance_index) index:u32)->Out {
 let m=live[index];let basis=mat3x3f(m.a.xyz,m.b.xyz,m.c.xyz);
 let time=lensView[0].x;let phase=m.b.w;let mode=m.c.w;
 var p=v.p.xyz;
 if mode==1. {p.x+=.094*pow(max(p.z,0.),1.55)*sin(p.z*4+phase+time*2.7+p.y*3.7);}
 if mode==2. {p.x+=.115*p.z*v.uv.z*sin(time*.8+v.uv.w+phase);}
 if mode==3. {p.y+=.15*sin(8*time+phase+p.x*8)*max(0.,-p.x);}
 if mode==4. {p.y+=.033*v.uv.z*sin(18.85*time+phase-2.7*v.uv.z);p.z+=.011*v.uv.w*sin(18.85*time+phase);}
 if mode==5. {p.z+=.19*sin(4*abs(p.y)-time*2)*abs(p.y);}
 let pos=basis*p*m.a.w+m.p.xyz;
 return Out(clip(pos),pos,basis*v.n.xyz,vec4f(v.c.xyz,v.n.w),vec4f(v.uv.xy,v.c.w,v.p.w));
}
@fragment fn solid_f(v:Out)->@location(0) vec4f {
 var n=normalize(v.normal);let p=v.pos;
 let V=normalize(lensView[1].xyz-p);let L=normalize(vec3f(-.57,-.23,1));
 var color=v.color.rgb;var glow=v.color.w;let kind=round(v.uv.w);
 if dot(n,V)<0. {n=-n;}
 let point=vec2f(p.x+p.y*.39,p.z+p.y*.69);
 if kind==2. {
   let u=mix(point,p.xy,smoothstep(.35,.91,n.z));
   let a=textureSampleLevel(rock,lin,u*.37,0,1.3).rgb;
   let b=textureSampleLevel(rock,lin,u*.75,1,1.).rgb;
   let sand=textureSampleLevel(rock,lin,u*.52,2,1.5).rgb;
   n=normalize(n+.64*(b-vec3f(.5,.5,.92)));
   let s=textureSampleLevel(rock,lin,point*.093,0,0.).rgb;
   color=mix(mix(a,s,.54)*vec3f(.58,.65,.82),sand*.65,smoothstep(.27,.75,v.uv.z));
   color*=.83+.18*clamp(n.z,0.,1.);
 }
 let hemi=clamp(.5+.5*n.z,0.,1.);let spec=pow(max(0.,dot(n,normalize(V+L))),27.);
 let rim=pow(1.-clamp(dot(n,V),0.,1.),3.);
 let light=.44+.26*hemi+.47*max(0.,dot(n,L));
 let bounce=vec3f(.64,.86,1.)*light;
 let warm=exp(-.65*dot(p-vec3f(-1.7,9.,-.3),p-vec3f(-1.7,9.,-.3)));
 let c=color*(bounce+glow*1.15+warm*vec3f(.41,.14,.12))+vec3f(.36,.79,.9)*(.105*spec+.059*rim);
 return vec4f(c,1.);
}

@fragment fn card_f(v:Out)->@location(0) vec4f {
 let a=textureSampleLevel(atlas,lin,v.uv.xy,0.);
 if a.a<.42{discard;}
 let b=textureSampleLevel(relief,lin,v.uv.xy,0.);
 let n=normalize(v.normal*sign(dot(lensView[1].xyz-v.pos,v.normal))*.48+vec3f(b.x-.5,-.35,b.y-.5));
 let l=.55+.19*n.z+.38*max(0.,dot(n,vec3f(-.49,-.19,.85)));
 return vec4f(a.rgb*(vec3f(.73,.92,1.04)*l+.56*b.a),1.);
}
@fragment fn reef_f(v:Out)->@location(0) vec4f {
 var n=normalize(v.normal);let p=v.pos;
 let V=normalize(lensView[1].xyz-p);let L=normalize(vec3f(-.57,-.23,1));
 var color=v.color.rgb;var glow=v.color.w;let kind=round(v.uv.w);
 if kind==3. {
   let a=textureSampleLevel(atlas,lin,v.uv.xy,0.);
   if a.a<.42 {discard;}
   let b=textureSampleLevel(relief,lin,v.uv.xy,0.);
   n=normalize(n*sign(dot(V,n))*.48+vec3f(b.x-.5,-.35,b.y-.5));
   color=a.rgb;glow=b.a*.44;
 }
 if dot(n,V)<0. {n=-n;}
 let point=vec2f(p.x+p.y*.39,p.z+p.y*.69);
 if kind==2. {
   let u=mix(point,p.xy,smoothstep(.35,.91,n.z));
   let a=textureSampleLevel(rock,lin,u*.37,0,1.3).rgb;
   let b=textureSampleLevel(rock,lin,u*.75,1,1.).rgb;
   let sand=textureSampleLevel(rock,lin,u*.52,2,1.5).rgb;
   n=normalize(n+.64*(b-vec3f(.5,.5,.92)));
   let s=textureSampleLevel(rock,lin,point*.093,0,0.).rgb;
   color=mix(mix(a,s,.54)*vec3f(.58,.65,.82),sand*.65,smoothstep(.27,.75,v.uv.z));
   color*=.83+.18*clamp(n.z,0.,1.);
 }
 let hemi=clamp(.5+.5*n.z,0.,1.);let spec=pow(max(0.,dot(n,normalize(V+L))),27.);
 let rim=pow(1.-clamp(dot(n,V),0.,1.),3.);
 let light=.44+.26*hemi+.47*max(0.,dot(n,L));
 let bounce=vec3f(.64,.86,1.)*light;
 let warm=exp(-.65*dot(p-vec3f(-1.7,9.,-.3),p-vec3f(-1.7,9.,-.3)));
 let c=color*(bounce+glow*1.15+warm*vec3f(.41,.14,.12))+vec3f(.36,.79,.9)*(.105*spec+.059*rim);
 return vec4f(c,1.);
}
// The game's bubbles behind a window: a thin bright rim, clear inside, a spark of the light above. Laid over the finished water, which would
// take them for its far end; so the water between them and the pane is reckoned here.
struct Bubble { @builtin(position) clip:vec4f, @location(0) q:vec2f, @location(1) far:f32 };
@vertex fn air_v(@builtin(vertex_index) n:u32,@builtin(instance_index) i:u32)->Bubble{
 let q=array<vec2f,6>(vec2f(-1,-1),vec2f(1,-1),vec2f(1,1),vec2f(-1,-1),vec2f(1,1),vec2f(-1,1))[n];
 let a=fleck[i];
 let corner=lensView[2].xyz*q.x+lensView[3].xyz*q.y;
 return Bubble(clip(a.xyz+corner*a.w),q,length(a.xyz-lensView[1].xyz));
}
@fragment fn air_f(v:Bubble)->@location(0) vec4f{
 let d=length(v.q);let step=max(fwidth(d),.02);
 if d>=1.{discard;}
 let cut=1.-smoothstep(1.-step,1.,d);
 // A bubble of a few pixels is a dot, not a ring that flickers.
 let small=smoothstep(.12,.5,step);
 let rim=mix(smoothstep(.5,.93,d)*(.62+.38*v.q.y/max(d,.01)),.5,small);
 let spot=(1.-smoothstep(.1,.26,length(v.q-vec2f(-.32,.42))))*(1.-small);
 // Air throws the light from above back: its rim is brighter than any water behind it, however far; only its red goes and it grows faint.
 let clear=exp(-vec3f(.1003,.0671,.0371)*.35*v.far);
 let light=mix(vec3f(.50,.82,.97),vec3f(.97,1.,1.),clamp(rim+spot,0.,1.));
 let colour=mix(vec3f(.62,.90,1.),light,clear);
 return vec4f(colour,cut*clamp(.10+.85*rim+.9*spot,0.,.95)*mix(.4,1.,clear.y));
}
struct Sprite { @builtin(position) clip:vec4f, @location(0) q:vec2f, @location(1) air:f32 };
@vertex fn particle_v(@builtin(vertex_index) n:u32,@builtin(instance_index) i:u32)->Sprite{
 let q=array<vec2f,6>(vec2f(-1,-1),vec2f(1,-1),vec2f(1,1),vec2f(-1,-1),vec2f(1,1),vec2f(-1,1))[n];
 let a=fleck[i];var p=a.xyz;let f=lensView[0].x;
 let air=i>=1390u;
 if air{
   let origin=array<f32,4>(.03,.14,.44,-.14)[(i-1390u)/43u];
   let d=a.z-origin;let d1=(d+f*(.27+a.w*9.))%3.8;
   p.z=origin+d1;p.x+=.163*(d1-d)+.06*(sin(6*d1+f)-sin(6*d));
 }else if lensView[5].x<0. {
    p+=vec3f(.34*sin(.31*f+p.y),.16*cos(p.x-.41*f),.32*sin(p.x+.24*f));
 }else{p+=vec3f(.035*f,0.,.024*f);}
 let corner=lensView[2].xyz*q.x+lensView[3].xyz*q.y;
 return Sprite(clip(p+corner*a.w*1.88),q,select(0.,1.,air));
}
@fragment fn particle_f(v:Sprite)->@location(0) vec4f{
 let d=length(v.q);let rim=exp(-92.*(d-.78)*(d-.78));
 let intensity=mix(.69*max(0.,1.-d),.65*rim+.58*exp(-48.*dot(v.q+vec2f(.37,-.52),v.q+vec2f(.37,-.52))),v.air);
 return vec4f(vec3f(.81,.98,1.),intensity);
}