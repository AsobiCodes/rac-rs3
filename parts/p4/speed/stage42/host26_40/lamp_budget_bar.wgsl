fn lampBar(q:vec2u,pos:vec3f,n:vec3f,v:vec3f,mirrorDir:vec3f,nv:f32,f0:vec3f,rough:f32,most:i32)->f32{
 var top=array<f32,6>(0.,0.,0.,0.,0.,0.);
RATE
  if(rating<=top[most]){continue;}
  var s=rating;
  for(var i=0;i<=most;i++){let t=top[i];if(s>t){top[i]=s;s=t;}}
 }
 return top[most];
}
