enable wgpu_ray_query;
struct Frame{eye:vec4f,r:vec4f,u:vec4f,f:vec4f,now:vec4f,prev:vec4f,params:array<vec4f,12>,tags:array<vec4u,512>,policy:vec4f}
fn tagged(slot:u32,bits:u32)->bool{return (cam.tags[slot>>2u][slot&3u]&bits)!=0u;}
@group(0) @binding(0) var<uniform> cam:Frame;
const wh=vec2f(2560.,1440.);
fn eye()->vec3f{return cam.eye.xyz+cam.r.xyz*cam.now.x;}
fn dir(p:vec2i)->vec3f{
 let q=(vec2f(p)+.5-cam.now.yz-wh*.5)*cam.r.w/1280.;
 return cam.f.xyz+cam.r.xyz*q.x-cam.u.xyz*q.y;
}
struct Item{x:vec4f,y:vec4f,z:vec4f,c:vec4f,h:vec4f,dist:vec4f}
struct Command {count:u32,instances:u32,start:u32,base:u32,first:u32}
@group(0) @binding(1) var<storage,read> items:array<Item>;
@group(0) @binding(2) var<storage,read> batch:array<vec4u>;
@group(0) @binding(3) var<storage,read_write> list:array<u32>;
@group(0) @binding(4) var<storage,read_write> tally:array<atomic<u32>>;
@group(0) @binding(5) var<storage,read_write> pyramid:array<f32>;
@group(0) @binding(6) var<storage,read_write> commands:array<Command>;
@group(0) @binding(7) var<storage,read_write> counts:array<atomic<u32>>;
@group(0) @binding(8) var depth:texture_depth_2d;
@group(0) @binding(9) var<storage,read> survivors:array<u32>;
struct Page{info:vec4f,gain:vec4f}
@group(0) @binding(10) var<storage,read> pages:array<Page>;
@group(0) @binding(11) var small:texture_2d_array<f32>;
@group(0) @binding(12) var med:texture_2d_array<f32>;
@group(0) @binding(13) var big:texture_2d_array<f32>;
@group(0) @binding(14) var linear:sampler;
var<workgroup> block:array<f32,64>;
@compute @workgroup_size(8,8) fn tiles(@builtin(global_invocation_id) id:vec3u,@builtin(local_invocation_index) k:u32,@builtin(workgroup_id) g:vec3u){
 let p=vec2i(id.xy*2u);
 block[k]=min(min(textureLoad(depth,p,0),textureLoad(depth,p+vec2i(1,0),0)),min(textureLoad(depth,p+vec2i(0,1),0),textureLoad(depth,p+1,0)));
 workgroupBarrier();
 for(var step=32u;step>0u;step>>=1u){
  if(k<step){block[k]=min(block[k],block[k+step]);}workgroupBarrier();
 }
 if(k==0u){pyramid[g.x+160u*g.y]=block[0];}
}
@compute @workgroup_size(8,8) fn coarse(@builtin(global_invocation_id) id:vec3u){
 if(id.y>=23u){return;}
 var m=1.;
 for(var j=0u;j<4u;j++){for(var i=0u;i<4u;i++){m=min(m,pyramid[id.x*4u+i+min(id.y*4u+j,89u)*160u]);}}
 pyramid[14400u+id.x+id.y*40u]=m;
}
fn hidden(xy:vec2f,h:vec2f,z:f32,d:f32)->bool{
 if(cam.prev.w==0. || z-d<1.){return false;}
 // Union of prior and current projected bounds plus depth-dependent guard for parallax.
 let old=xy+vec2f(cam.now.x-cam.prev.x,0.);
 let near=z-d;let far=z+d;
 let lo=min((min(xy,old)-h)/near,(min(xy,old)-h)/far)*(1280./cam.r.w)+wh*.5-3.;
 let hi=max((max(xy,old)+h)/near,(max(xy,old)+h)/far)*(1280./cam.r.w)+wh*.5+3.;
 if(any(lo<vec2f(0.))||any(hi>=wh)||any(hi-lo>vec2f(252.))){return false;}
 let large=any(hi-lo>vec2f(47.));let tile=select(16.,64.,large);
 let offset=select(0u,14400u,large);let stride=select(160u,40u,large);
 let a=vec2u(lo/tile);let b=vec2u(hi/tile);
 for(var j=a.y;j<=b.y;j++){for(var i=a.x;i<=b.x;i++){
  if(pyramid[offset+j*stride+i]<=cam.params[7].w/(near-.26)+cam.params[10].w){return false;}
 }}
 return true;
}
// Retest costly instanced LODs only after the existing broad test misses.
// A stationary eye projects a box with positive depth to the convex hull of
// the eight projected corners. Keep the existing jitter and depth guards.
// Clipping is safe here because the eye, basis and viewport are unchanged.
fn detail_hidden(c:vec3f,h:vec3f,near:f32)->bool{
 if(near<1. || any(eye()!=cam.params[7].xyz) || any(cam.f.xyz!=cam.params[10].xyz) ||
    any(cam.r.xyz!=cam.params[8].xyz) || any(cam.u.xyz!=cam.params[9].xyz)){return false;}
 var lo=wh;var hi=vec2f(0.);
 for(var k=0u;k<8u;k++){
  let a=c+select(-h,h,(vec3u(k)&vec3u(1u,2u,4u))!=vec3u(0u));
  let p=wh*.5+vec2f(dot(a,cam.r.xyz),-dot(a,cam.u.xyz))*(1280./cam.r.w)/dot(a,cam.f.xyz);
  lo=min(lo,p);hi=max(hi,p);
 }
 lo=clamp(lo-3.,vec2f(0.),wh-1.);hi=clamp(hi+3.,vec2f(0.),wh-1.);
 if(any(hi-lo>vec2f(252.))){return false;}
 let a=vec2u(lo/16.);let b=vec2u(hi/16.);
 let limit=cam.params[7].w/(near-.26)+cam.params[10].w;
 for(var j=a.y;j<=b.y;j++){for(var i=a.x;i<=b.x;i++){
  if(pyramid[j*160u+i]<=limit){return false;}
 }}
 return true;
}
// Which form of a group is drawn at this depth. A form that was drawn in the last picture stays until the eye is 7 % nearer
// than where it came, so a camera that stands on the line does not make it flicker.
fn past(near:f32,limit:f32,held:bool)->bool{return near>=limit*select(1.,.93,held);}
// An end that goes by size (`h.w` below 0): a finer picture or a zoom moves it out, never a coarser one in.
fn reach()->f32{return min(1.,3845.12*cam.r.w/wh.x);}
fn form(it:Item,k0:u32,depth:f32,old:i32)->u32{
 let n=u32(it.dist.z);
 if(n<2u){return 0u;}
 // The last line of the table: the factor of the Draw distance row.
 let pace=bitcast<f32>(batch[arrayLength(&batch)-1u].x);
 let near=depth*select(1.,pace,pace>=.05&&pace<=8.);
 let last=i32(n)-1;
 if(n<4u){return min(u32(last),select(0u,1u,past(near,it.dist.x,old>=1))+select(0u,1u,past(near,it.dist.y,old>=2)));}
 // Groups with forms of our own (between.rs): near, one or two new ones, middle, far; behind them the depths of the new ones.
 if(past(near,it.dist.y,old>=last)){return u32(last);}
 if(past(near,it.dist.x,old>=last-1)){return u32(last-1);}
 let size=sqrt(max(dot(vec3f(it.x.x,it.y.x,it.z.x),vec3f(it.x.x,it.y.x,it.z.x)),
  max(dot(vec3f(it.x.y,it.y.y,it.z.y),vec3f(it.x.y,it.y.y,it.z.y)),dot(vec3f(it.x.z,it.y.z,it.z.z),vec3f(it.x.z,it.y.z,it.z.z)))));
 for(var t=last-2;t>0;t--){
  if(past(near,size*bitcast<f32>(batch[k0+n+u32(t)-1u].x),old>=t)){return u32(t);}
 }
 return 0u;
}
// The bodies the eye stands in: drawn by themselves (src/inside.rs). The list is filled from the front.
@group(0) @binding(22) var<storage,read> alone:array<u32>;
fn apart(id:u32)->bool{
 for(var i=0u;i<arrayLength(&alone);i++){if(alone[i]==0xffffffffu){break;}if(alone[i]==id){return true;}}
 return false;
}
@compute @workgroup_size(64) fn cull(@builtin(global_invocation_id) id:vec3u){
 if(id.x>=arrayLength(&items)){return;}
 let was=choice[id.x];
 choice[id.x]=0u;if(apart(id.x)){return;}
 // 1/1024: a piece of another part of the map (the host, coverage/elsewhere.rs).
 let it=items[id.x];if(it.h.w==.0009765625||it.dist.w<0.||(it.dist.w==1.&&cam.policy.y<.5)){return;}let c=it.c.xyz-eye();let h=it.h.xyz;
 let z=dot(cam.f.xyz,c);let d=dot(abs(cam.f.xyz),h);let near=z-d;
 let xy=vec2f(dot(cam.r.xyz,c),-dot(cam.u.xyz,c));
 let span=vec2f(dot(abs(cam.r.xyz),h),dot(abs(cam.u.xyz),h));
 // The packet's 300-unit ceiling marks full-range room geometry.
 // Keep authored shorter ranges for detail and let the projection clip the room.
 let pastRange=it.h.w!=300. && select(near>it.h.w,near*reach()>=-it.h.w,it.h.w<0.);
 if(z+d<cam.params[7].w/(1.-cam.params[10].w)||pastRange||any(abs(xy)>span+(z+d)*vec2f(cam.r.w,cam.u.w)+.01)){return;}
 // Bound the *same* corner against each frustum plane. Independent
 // extents on x and z could keep a large placement wholly off screen.
 // The slope includes native jitter plus two extra pixels on every edge.
 let pads=(abs(cam.now.yz)+vec2f(2.))*2./wh;
 let cone=vec2f(cam.r.w,cam.u.w)*(vec2f(1.)+pads);
 let bx=cam.f.xyz*cone.x;
 let by=cam.f.xyz*cone.y;
 let sideX=cam.r.xyz*select(-1.,1.,xy.x>=0.);
 let sideY=cam.u.xyz*select(1.,-1.,xy.y>=0.);
 let support=vec2f(dot(abs(sideX-bx),h),dot(abs(sideY-by),h));
 if(near>.01 && any(abs(xy)>z*cone+support+vec2f(.02))){return;}
 atomicAdd(&counts[2],1u);
 if(cam.eye.w>0.&&hidden(xy,span,z,d)){atomicAdd(&counts[3],1u);return;}
 // On large scenery the reduced mesh can lose the entire silhouette.
 // Keep the full mesh when its extent exceeds the last transition range.
 let oversized=it.h.w==300. && max(h.x,max(h.y,h.z))>=it.dist.y && batch[u32(it.c.w)].z>0u;
 let k0=u32(it.c.w);
 // The form goes by the true distance to the body's box: the depth along the view (`near`) changes when the camera only turns.
 // RAC_TUNE form_turn=0 (a word at the end of the table): by the depth again.
 let far=select(length(max(abs(c)-h,vec3f(0.))),near,batch[arrayLength(&batch)-1u].y==1u);
 let tier=select(form(it,k0,far,select(-1,i32(was-1u-k0),was>k0)),0u,oversized);
 let k=k0+tier;
 if(cam.eye.w>0. && cam.prev.w>0. && it.dist.z>1. && batch[k].y>=3072u && detail_hidden(c,h,near)){
  atomicAdd(&counts[3],1u);return;
 }
 atomicAdd(&counts[4u+min(tier,2u)],1u);
 choice[id.x]=k+1u;
 atomicAdd(&tally[k],1u);
}
// Strict Greater retains the first draw. Both command streams and the
// instances within each command must follow a fixed order across waves.
@group(0) @binding(19) var<storage,read_write> choice:array<u32>;
@group(0) @binding(20) var<storage,read> candidates:array<u32>;
var<workgroup> bits:array<atomic<u32>,8>;

// Exclusive ranks (xy) and totals (zw) for two independent filters.
fn ranks(lane:u32,keep:vec2<bool>)->vec4u{
 if(lane<8u){atomicStore(&bits[lane],0u);}
 workgroupBarrier();
 let word=lane/32u;
 let bit=1u<<(lane%32u);
 if(keep.x){atomicOr(&bits[word],bit);}
 if(keep.y){atomicOr(&bits[word+4u],bit);}
 workgroupBarrier();
 var rank=vec2u(0);var total=vec2u(0);
 for(var i=0u;i<4u;i++){
  let pair=vec2u(atomicLoad(&bits[i]),atomicLoad(&bits[i+4u]));
  if(i==word){rank=total+countOneBits(pair&vec2u(bit-1u));}
  total+=countOneBits(pair);
 }
 workgroupBarrier();
 return vec4u(rank,total);
}

@compute @workgroup_size(128) fn compact(@builtin(workgroup_id) g:vec3u,@builtin(local_invocation_index) lane:u32){
 let n=arrayLength(&batch);
 if(g.x==0u){
  if(g.y!=0u){return;}
  var offset=vec2u(0);
  for(var start=0u;start<n;start+=128u){
   let k=start+lane;
   var b=vec4u(0);var vis=0u;
   if(k<n){
    let idx=candidates[arrayLength(&candidates)-n+k];
    b=batch[idx];vis=atomicLoad(&tally[idx]);
   }
   let keep=select(vec2(false),b.yz>vec2u(0),vis!=0u);
   let scan=ranks(lane,keep);
   if(keep.x){commands[offset.x+scan.x]=Command(b.y,vis,b.x,0u,b.w);}
   if(keep.y){commands[n+offset.y+scan.y]=Command(b.z,vis,b.x+b.y,0u,b.w);}
   offset+=scan.zw;
  }
  if(lane==0u){atomicStore(&counts[0],offset.x);atomicStore(&counts[1],offset.y);}
  return;
 }
 // One group per disjoint list. No dependence on the order of cull atomics.
 let k=g.y*65534u+g.x-1u;
 if(k>=n){return;}
 let b=batch[k];
 let vis=atomicLoad(&tally[k]);
 if(lane==0u && vis>0u){atomicAdd(&counts[7],(b.y+b.z)/3u*vis);}
 var end=arrayLength(&candidates)-n;
 if(k+1u<n){end=batch[k+1u].w;}
 if(end==b.w+1u){
  if(lane==0u){list[b.w]=candidates[b.w];}
  return;
 }
 var offset=0u;
 for(var start=b.w;start<end;start+=128u){
  var id=0u;var keep=false;
  if(start+lane<end){
   id=candidates[start+lane];
   keep=choice[id]==k+1u;
  }
  let scan=ranks(lane,vec2(keep,false));
  if(keep){list[b.w+offset+scan.x]=id;}
  offset+=scan.z;
 }
}

struct Out{@builtin(position) clip:vec4f,@location(0) uv:vec2f,@location(1) n:vec3f,@location(2) rgb:vec3f,@location(3) @interpolate(flat) slot:u32,@location(4) world:vec3f,@location(5) delta:vec3f,@location(6) previous:vec3f,@location(7) @interpolate(flat) finish:f32}
@vertex fn vertex(@location(0) v:vec4f,@location(1) uv:vec2f,@location(2) color:vec4f,@location(3) norm:vec4f,@builtin(instance_index) index:u32)->Out{
 let it=items[survivors[index]];
 let p=vec4f(v.xyz,1.);
 var x=vec3f(dot(it.x,p),dot(it.y,p),dot(it.z,p))-eye();
 var past=vec3f(0.);
 if(afloat(norm.w)){let root=vec3f(it.x.w,it.y.w,it.z.w);let lean=current(root,v.xyz,color.a,cam.now.w);x+=lean;past=current(root,v.xyz,color.a,cam.now.w-.0125)-lean;}
 if(it.h.w<0.){
  // It shrinks into its foot over the last part of the way, so nothing leaves in one step.
  let c=it.c.xyz-eye();
  let left=saturate((1.+(dot(cam.f.xyz,c)-dot(abs(cam.f.xyz),it.h.xyz))*reach()/it.h.w)*5.);
  let foot=vec3f(it.x.w,it.y.w,it.z.w)-eye();
  x=foot+(x-foot)*left;past*=left;
 }
 let cof=mat3x3f(cross(it.y.xyz,it.z.xyz),cross(it.z.xyz,it.x.xyz),cross(it.x.xyz,it.y.xyz));
 let n=normalize(norm.xyz*cof+vec3f(0.,0.,1e-12))*sign(dot(it.x.xyz,cof[0]));
 let z=dot(x,cam.f.xyz);
 let xy=vec2f(dot(x,cam.r.xyz)/cam.r.w,dot(x,cam.u.xyz)/cam.u.w)+cam.now.yz*vec2f(2.,-2.)/wh*z;
 var ink=color.rgb;
 if(tagged(u32(v.w),32u)){ink=vec3f(.5+.5*v.xy/cam.params[0].w,.5);}
 var chartUV=uv;
 if(norm.w>.50 && norm.w<.51){chartUV=reliefChart(uv,it.c.xyz);}
 var centre=x-(it.c.xyz-eye());
 if(herbarium(norm.w)){centre.x=color.a;}
 return Out(vec4f(xy,cam.params[7].w+cam.params[10].w*z,z),chartUV,n,ink,u32(v.w),x,centre,x+eye()+past,norm.w);
}
@group(0) @binding(15) var<storage,read> prior:array<vec4f>;
@vertex fn moving(@location(0) v:vec4f,@location(1) uv:vec2f,@location(2) tint:vec4f,@location(3) norm:vec4f,@builtin(vertex_index) ix:u32)->Out{
 let x=v.xyz-eye();let z=dot(x,cam.f.xyz);
 let xy=vec2f(dot(x,cam.r.xyz)/cam.r.w,dot(x,cam.u.xyz)/cam.u.w)+cam.now.yz*vec2f(2.,-2.)/wh*z;
 var ink=tint.rgb;
 let slot=u32(v.w);let flags=cam.tags[slot>>2u][slot&3u];
 if((flags&0x3f1080u)==0x301080u){
  let word=pack4x8unorm(tint);
  ink=vec3f(vec2f(f32(word&4095u),f32((word>>12u)&4095u))/4095.,0.);
 }
 return Out(vec4f(xy,cam.params[7].w+cam.params[10].w*z,z),uv,norm.xyz,ink,u32(v.w),x,vec3f(0.),prior[ix].xyz,0.);
}
struct Winner{@location(0) packed:vec4u,@location(1) velocity:vec2f}
fn encode(v:Out)->Winner{
 let dx=dpdx(v.uv);let dy=dpdy(v.uv);
 let rho=clamp(.5*log2(max(max(dot(dx,dx),dot(dy,dy)),1e-14))+24.,0.,31.);
 let softN=normalize(v.n+vec3f(0.,0.,.00001));
 let gn=normalize(cross(dpdx(v.world),dpdy(v.world))+vec3f(0.,0.,1.e-12));
 var n=normalize(mix(softN,select(gn,-gn,dot(softN,gn)<0.),select(select(.0,.76,tagged(v.slot,2u)),.86,tagged(v.slot,1u))));
 if(v.finish< -.62 && v.finish> -.64){n=softN;}
 // Host switch params[11].x (< -.5 = on): the point normal of the suit is turned by its face, not by the eye alone (pale patches). Only wardrobe pages; not fur, eyes, teeth.
 let kind7=(cam.tags[v.slot>>2u][v.slot&3u]>>16u)&63u;
 if(cam.params[11].x< -.5 && tagged(v.slot,4096u) && tagged(v.slot,4194304u) && kind7>=1u && kind7<=30u && kind7!=4u && kind7!=5u && kind7!=13u && kind7!=15u && kind7!=16u && kind7!=17u && kind7!=18u){
  let e=-normalize(v.world);let f=select(-gn,gn,dot(gn,e)>=0.);let s=select(-softN,softN,dot(softN,f)>=0.);
  n=select(f,s,dot(f,s)>.48 && dot(s,e)>0.);
 }
 var bake=v.rgb;
 if(tagged(v.slot,2u)){
  // Radial trim profile. Thresholds come from the scene descriptor.
  let a=atan2(v.delta.y,v.delta.x);let angle=(floor(a*1.2732395)+.5)*.78539816;
  let axis=vec2f(cos(angle),sin(angle));let h=v.delta.z;
  let r=dot(axis,v.delta.xy);
  let shoulder=smoothstep(cam.params[4].y-.67*cam.params[4].x,cam.params[4].y+.57*cam.params[4].x,r);
  let top=normalize(vec3f(v.delta.xy*.56,1.));
  let bevel=normalize(vec3f(axis,1.06));
  n=normalize(mix(vec3f(axis,.1),mix(top,bevel,shoulder),smoothstep(-cam.params[4].w,1.5*cam.params[4].w,h)));
  n=normalize(mix(n,softN*sign(dot(softN,n)),.19));
  let seam=exp(-abs(r-cam.params[4].y)*224.)+exp(-abs(h-cam.params[4].z)*240.);
  bake=vec3f(.27+.14*smoothstep(-.067,.01,h)+.4*seam);
 }
 let major=select(dx,dy,dot(dx,dx)<dot(dy,dy));
 let minor=abs(dx.x*dy.y-dx.y*dy.x)/max(.0000001,dot(major,major));
 let anis=u32(round(saturate(1.-minor)*63.));
 let angle=major*inverseSqrt(max(1.e-16,dot(major,major)));
 let off=v.previous-cam.params[7].xyz;
 let xy=vec2f(dot(off,cam.params[8].xyz)/cam.params[8].w,-dot(off,cam.params[9].xyz)/cam.params[9].w);
 let prev=(xy/max(.1,dot(off,cam.params[10].xyz))+1.)*.5*wh;
 let motion=select(vec2f(0.),prev-v.clip.xy+cam.now.yz,cam.prev.w>.5);
 return Winner(vec4u(pack2x16unorm(fract(v.uv)),pack4x8snorm(vec4f(n,angle.x)),pack4x8unorm(vec4f(bake,angle.y*.5+.5)),v.slot|(u32(rho*256.)<<12u)|(anis<<26u)),motion);
}
@group(0) @binding(16) var supplementary_scene:acceleration_structure;
// Live bodies, one pipeline of their own: a page with the mark 0x04000000 has holes (crowd.rs), and nothing is drawn there. Half covered counts
// as solid: the softer rim is drawn by the ordered blend pass of the regular draw.
@fragment fn moving_cut(v:Out)->Winner{
 let dx=dpdx(v.uv);let dy=dpdy(v.uv);
 let w=moving_pixel(v);
 if(tagged(v.slot,67108864u) && textureSampleGrad(med,linear,v.uv,i32(pages[v.slot].info.y),dx,dy).a<.5){discard;}
 return w;
}
@fragment fn moving_solid(v:Out)->Winner{return moving_pixel(v);}
fn moving_pixel(v:Out)->Winner{
 var w=encode(v);
 let ds=dpdx(v.rgb.xy);let dt=dpdy(v.rgb.xy);
 // Preserve the integer part of encoded equipment UVs before wrapping.
 // RGB is otherwise neutral on these skin draws. Preserve anisotropy in A.
 let flags=cam.tags[v.slot>>2u][v.slot&3u];
 let style=(flags>>16u)&63u;
 if((flags&4224u)==4224u){
  if(style==49u){
   // The two bytes interpolate independently. Recombine before rounding
   // so an edge that crosses a byte boundary stays perfectly continuous.
   let h=u32(round(clamp(dot(v.rgb.xy,vec2f(255.,65280.)),0.,65535.)));
   w.packed.z=(w.packed.z&0xffff0000u)|h;
   return w;
  }
  if(style==52u){
   // The place in a liquid (liquid.wgsl), finer than the corners have it.
   let q=vec3u(round(saturate(v.rgb)*vec3f(2047.,2047.,1023.)));
   w.packed.z=q.x|(q.y<<11u)|(q.z<<22u);
   return w;
  }
  if(style==48u){
   // Reconstruct the signed unit major axis from X and the stored Y sign.
   let mip=clamp(round(4.*(24.+.5*log2(max(1.e-14,max(dot(ds,ds),dot(dt,dt)))))),0.,127.);
   let q=vec2u(round(saturate(v.rgb.xy)*4095.));
   w.packed.z=(w.packed.z&0x80000000u)|q.x|(q.y<<12u)|(u32(mip)<<24u);
   return w;
  }
  if(style>=31u && style<=39u && v.uv.y< -9.){
   let uv=v.uv;
   var k=8192u;
   if(uv.x>=10. && uv.x<45. && uv.y>=-45.){
    let code=(i32(floor(uv.x))-10)*35-i32(floor(uv.y))-10;
    if(code>=0 && code<421){k=u32(code);}
   }else if(all(uv<vec2f(-9.)) && all(uv>vec2f(-47.,-113.))){
    let band=vec2u(floor(-uv)-vec2f(9.));
    k=512u+band.x+38u*band.y;
    if(band.x==30u){
     let px=vec2u(v.clip.xy)&vec2u(3u);
     let bayer=array<u32,16>(0,8,2,10,12,4,14,6,3,11,1,9,15,7,13,5);
     let facing=saturate(abs(dot(normalize(v.n),normalize(v.world))));
     if((f32(bayer[px.x+4u*px.y])+.5)/16.>.26+.53*pow(1.-facing,5.)){discard;}
    }
   }
   if(k<8192u){
    let rho=(w.packed.w>>12u)&16383u;
    let mip=u32(clamp(round(f32(rho)/64.-32.),0.,63.));
    w.packed.w=v.slot|(k<<12u)|0x02000000u|(mip<<26u);
   }
  }
  return w;
 }
 if(tagged(v.slot,128u) && v.uv.y>=-45. && v.uv.y< -9.){
  let x=v.uv.x-select(0.,1024.,v.uv.x>=1024.);
  let code=(i32(floor(x))-10)*35-i32(floor(v.uv.y))-10;
  if(x>=10. && x<45. && code>=0 && code<421){
   w.packed.z=(w.packed.z&0xff000000u)|0x00ea0000u|u32(code);
  }
 }
 return w;
}
@fragment fn solid(v:Out)->Winner{
 let result=encode(v);
 // Optional distant outcrops only. Coverage is continuous in the host, dithered here.
 if(tagged(v.slot,2147483648u)){
  let t=length(v.world);
  // Faces inside the level are taken out when the map is read (winner/sunk.rs).
  let fade=smoothstep(.4,1.2,t)*(1.-smoothstep(263.41,371.,t));
  let noise=fract(52.982*fract(dot(floor(v.clip.xy),vec2f(.06711056,.00583715))));
  if(fade<=noise){discard;}
  // The host chooses only its first opaque ray hit. A hidden near hit also
  // suppresses every deeper member of the extension on that ray.
  var rq:ray_query;
  rayQueryInitialize(&rq,supplementary_scene,RayDesc(5u,1u,.027,t-.008,eye(),normalize(v.world)));
  rayQueryProceed(&rq);
  if(rayQueryGetCommittedIntersection(&rq).kind!=0u){discard;}
 }
 return result;
}
@fragment fn cutout(v:Out)->Winner{
 let a=pages[v.slot].info;let l=i32(a.y);let enc=encode(v);
 let dx=dpdx(v.uv);let dy=dpdy(v.uv);
 let foot=max(length(dpdx(v.world)),length(dpdy(v.world)));
 var alpha=1.;
 switch u32(a.x){
 case 0u:{alpha=textureSampleGrad(small,linear,v.uv,l,dx,dy).a;}
 case 1u:{
  let lawn=textureSampleGrad(med,linear,v.uv,l,dx,dy);
  alpha=lawn.a;
  if(herbarium(v.finish) && leafBed(v,lawn.g,foot)<0.){discard;}
 }
 default:{alpha=textureSampleGrad(big,linear,v.uv,l,dx,dy).a;}
 }
 if(alpha<.36){discard;}return enc;
}
// One unique chart per strike, stable across all distance levels and views.
// The normal's spare byte is written only on explicitly authored vertices.
fn reliefChart(uv:vec2f,centre:vec3f)->vec2f {
    let id=vec3u(abs(round(centre*173.)));
    var h=id.x*1973u+id.y*9277u+id.z*26699u;
    h=(h^(h>>15u))*2246822519u;
    h^=h>>13u;
    let tile=vec2f(f32(h&3u),f32((h>>2u)&3u));
    let corner=uv-vec2f(.5,1.5);
    let axis=select(corner,corner.yx,(h&16u)!=0u);
    let signUV=select(vec2f(1.),vec2f(-1.),(vec2u(h)&vec2u(32u,64u))!=vec2u(0u));
    return (tile+.5+axis*signUV*.984375)*.25;
}


// Only indexed moss overlays bear this mark. The spare colour channel is
// the edge distance interpolated over the stitched meadow, independent of UV.
fn herbarium(mark:f32)->bool {return abs(mark-91./127.)<.003;}
// Plants under water: points with this mark lean in a slow current. The colour's spare channel is the share of it, 0 at the foot.
fn afloat(mark:f32)->bool {return abs(mark-101./127.)<.003;}
fn current(root:vec3f,at:vec3f,share:f32,t:f32)->vec3f{
 let q=dot(root.xy,vec2f(.21,.16));let s=share*share;
 let a=sin(t*.53+q)+.38*sin(t*1.17+q*2.3+at.z*.35);let b=sin(t*.41+q*1.4+1.7)+.38*sin(t*.97+q*1.9+at.z*.41);
 let flutter=.035*share*sin(t*1.9+at.z*3.1+at.x*2.3+q*5.);
 return vec3f(.30*s*a+flutter,.24*s*b-.6*flutter,-.05*s*abs(a)+.4*flutter);
}
fn leafWash(u:vec2f)->f32{
 let p=floor(u);
 let m=fract(u);let f=m*m*(3.-2.*m);
 let a=vec4f(p.x,p.x+1.,p.x,p.x+1.);
 let b=vec4f(p.y,p.y,p.y+1.,p.y+1.);
 let h=fract(.1031*a+.11369*b);
 let n=fract((a*.0973+b*.0831+31.71)*h*(33.33+h));
 return mix(mix(n.x,n.y,f.x),mix(n.z,n.w,f.x),f.y);
}
fn leafBed(v:Out,grain:f32,foot:f32)->f32 {
 let w=v.world+eye();
 let p=w.xy+vec2f(.615,-.37)*w.z;
 let base=leafWash(p*4.29);
 let edge=leafWash(vec2f(.78*p.x+.63*p.y,.63*p.x-.78*p.y)*14.62);
 let cut=leafWash(p*51.75);
 let detail=1.-smoothstep(.007,.036,foot);
 let fingers=(.43*base+.31*edge+.19*mix(.5,cut,detail)+.07*saturate(grain*5.));
 let low=1.-smoothstep(.02,.083,foot);
 let edgeDistance=v.delta.x;
 // Coarse samples retain a similar footprint. Fine silhouettes follow
 // the ground while the camera moves, with no screen-space dissolve.
 return mix(.52, fingers, .38+.62*low)+edgeDistance*.79-.864;
}
