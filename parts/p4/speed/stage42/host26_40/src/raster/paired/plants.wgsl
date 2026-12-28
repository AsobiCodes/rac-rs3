// After the original affine row comparison and the CPU's batch-wide
// normal.w != 101 check, each vertex follows a segment from the local
// origin to an indexed position. Include both ends at every fade phase.
fn pairPlantBlocked(it:Item,b:Bounds)->bool{
 if(!(it.h.w< -0.001 && it.h.w>= -1e5) ||
    !all(abs(it.c.xyz)<=vec3f(1e5)) || !all(it.h.xyz>=vec3f(0.)) || !all(it.h.xyz<=vec3f(1e5)) ||
    !all(abs(eye())<=vec3f(1e5)) || !all(abs(cam.f.xyz)<=vec3f(2.)) ||
    !all(abs(cam.r.xyz)<=vec3f(2.)) || !all(abs(cam.u.xyz)<=vec3f(2.)) ||
    !all(abs(cam.now.yz)<=vec2f(4.)) ||
    !(cam.r.w>.0001 && cam.r.w<1e4 && cam.u.w>.0001 && cam.u.w<1e4) ||
    !(cam.params[7].w>0. && cam.params[7].w<=1e5 && abs(cam.params[10].w)<1.)){
  return false;
 }
 let lo=min(vec3f(0.),b.mid.xyz-b.half_size.xyz);
 let hi=max(vec3f(0.),b.mid.xyz+b.half_size.xyz);
 // Cover the CPU midpoint and radius round trip and this re-centering.
 // blocked adds a second guard scaled by the absolute transform and eye
 // for the world-space dot products, subtraction and foot interpolation.
 let pad=0.000004*(vec3f(1.)+abs(b.mid.xyz)+b.half_size.xyz);
 let plantBox=Bounds(vec4f((hi+lo)*.5,b.mid.w),vec4f((hi-lo)*.5+pad,b.half_size.w));
 return blocked(it,plantBox);
}
