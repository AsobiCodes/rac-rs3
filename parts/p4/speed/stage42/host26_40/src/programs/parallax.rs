//! Overlap independent texture reads within one pixel. Keep the existing
//! first-crossing tests, tile wrapping, binary decisions and final interpolation.
use super::geology::tuned;

pub(super) fn adapt(_d: &wgpu::Device, text: &mut String) {
    if tuned("parallax", 0.) <= 0.5 || text.contains("fn e28row(")
        || std::env::var_os("RAC_E28_TAP").is_some()
        || std::env::var_os("RAC_WGSL_DIR").is_some()
    {
        return;
    }
    // The host assembles both LF and CRLF includes. Preserve the surrounding
    // program and leave any nonstandard search on its original path.
    if text.contains("if(edge*size>=.52*exp2(ceil(m))){return textureSampleLevel(atlas,linear,tile.xy+at*tile.z,i32(tile.w),m);}")
        && text.contains("return mix(tileLevel(tile,at,low),tileLevel(tile,at,i32(ceil(m))),m-floor(m));")
        && replace(text, GROUP, "let h=paraHeight4(tile,st,ray,mip,u);")
    {
        replace(text, ATLAS, ATLAS_PAIR);
        text.push_str(include_str!("parallax/height.wgsl"));
    }
    replace(text, PANEL, PANEL_PAIR);
    replace(text, PAGE, PAGE_GROUP);
    if text.contains("fn stoneSteps()->i32{return i32(budget(8.,4.,0.));}") {
        replace(text, FLOOR, FLOOR_GROUP);
        replace(text, STONE, STONE_PAIR);
    }
}

fn replace(text: &mut String, from: &str, to: &str) -> bool {
    let crlf;
    let needle = if text.contains(from) { from } else {
        crlf = from.replace('\n', "\r\n");
        crlf.as_str()
    };
    let mut found = text.match_indices(needle);
    let Some((at, _)) = found.next() else { return false };
    if found.next().is_some() { return false; }
    text.replace_range(at..at + needle.len(), to);
    true
}

const GROUP: &str = r#"let h=vec4f(reliefTile(tile,st+u.x*ray,mip).z,
      reliefTile(tile,st+u.y*ray,mip).z,
      reliefTile(tile,st+u.z*ray,mip).z,
      reliefTile(tile,st+u.w*ray,mip).z);"#;

// Two binary steps: the second midpoint is either (a+t)/2 or (t+b)/2.
// Issue all three reads before testing t. Only the selected child's test is
// used, including for non-monotone profiles. Keep the original fifth step.
const ATLAS: &str = "for(var i=0;i<i32(budget(5.,5.,2.));i++){let t=(a+b)*.5;if(t+reliefTile(tile,st+t*ray,mip).z>=1.){b=t;}else{a=t;}}";
const ATLAS_PAIR: &str = r#"let paraCount=i32(budget(5.,5.,2.));
    for(var i=0;i+1<paraCount;i+=2){
     let t=(a+b)*.5;let leftT=(a+t)*.5;let rightT=(t+b)*.5;
     let heights=paraHeight3(tile,st,ray,mip,vec3f(t,leftT,rightT));
     let firstHit=t+heights.x>=1.;
     if(firstHit){b=t;}else{a=t;}
     let nextT=select(rightT,leftT,firstHit);
     if(nextT+select(heights.z,heights.y,firstHit)>=1.){b=nextT;}else{a=nextT;}
    }
    if((paraCount&1)!=0){let t=(a+b)*.5;if(t+reliefTile(tile,st+t*ray,mip).z>=1.){b=t;}else{a=t;}}"#;

const PANEL: &str = "for(var i=0;i<4;i++){let t=.5*(a+b);if(t+textureSampleLevel(atlas,linear,tileUV(u0+ray*t,repeat),panel,mip).z>=1.){b=t;}else{a=t;}}";
const PANEL_PAIR: &str = r#"for(var i=0;i<4;i+=2){
   let t=.5*(a+b);let leftT=.5*(a+t);let rightT=.5*(t+b);
   let midH=textureSampleLevel(atlas,linear,tileUV(u0+ray*t,repeat),panel,mip).z;
   let leftH=textureSampleLevel(atlas,linear,tileUV(u0+ray*leftT,repeat),panel,mip).z;
   let rightH=textureSampleLevel(atlas,linear,tileUV(u0+ray*rightT,repeat),panel,mip).z;
   let firstHit=t+midH>=1.;
   if(firstHit){b=t;}else{a=t;}
   let nextT=select(rightT,leftT,firstHit);
   if(nextT+select(rightH,leftH,firstHit)>=1.){b=nextT;}else{a=nextT;}
  }"#;

const PAGE: &str = r#"for(var i=1.;i<=steps;i+=1.){
      let t=i/steps;let gap=1.-textureSampleLevel(pagePair,linear,uv+t*ray,layer+1,mip).r-t;
      if(gap<=0.){hit=mix(t0,t,g0/max(.0001,g0-gap));break;}
      t0=t;g0=gap;
     }"#;

// Clamp unused lanes to the final original tap; never sample beyond it.
const PAGE_GROUP: &str = r#"for(var i=1.;i<=steps;i+=4.){
      let t=min(vec4f(i,i+1.,i+2.,i+3.),vec4f(steps))/steps;
      let samples=vec4f(textureSampleLevel(pagePair,linear,uv+t.x*ray,layer+1,mip).r,
       textureSampleLevel(pagePair,linear,uv+t.y*ray,layer+1,mip).r,
       textureSampleLevel(pagePair,linear,uv+t.z*ray,layer+1,mip).r,
       textureSampleLevel(pagePair,linear,uv+t.w*ray,layer+1,mip).r);
      let gStep=vec4f(1.)-samples-t;
      if(gStep.x<=0.){hit=mix(t0,t.x,g0/max(.0001,g0-gStep.x));break;}
      if(gStep.y<=0.){hit=mix(t.x,t.y,gStep.x/max(.0001,gStep.x-gStep.y));break;}
      if(gStep.z<=0.){hit=mix(t.y,t.z,gStep.y/max(.0001,gStep.y-gStep.z));break;}
      if(gStep.w<=0.){hit=mix(t.z,t.w,gStep.z/max(.0001,gStep.z-gStep.w));break;}
      t0=t.w;g0=gStep.w;
     }"#;

const FLOOR: &str = r#"for(var k=1;k<=stoneSteps();k++){
        let now=f32(k)*amount;
        let h=finishLayer(uv+dx*now,0,mip).z+now-1.;
        if(h>=0.){f=now-amount*h/max(.0001,h-last);break;}
        last=h;
    }"#;
const FLOOR_GROUP: &str = r#"for(var k=1;k<=stoneSteps();k+=4){
        let u=vec4f(f32(k),f32(k+1),f32(k+2),f32(k+3))*amount;
        let h=vec4f(finishLayer(uv+dx*u.x,0,mip).z,finishLayer(uv+dx*u.y,0,mip).z,
            finishLayer(uv+dx*u.z,0,mip).z,finishLayer(uv+dx*u.w,0,mip).z)+u-vec4f(1.);
        if(h.x>=0.){f=u.x-amount*h.x/max(.0001,h.x-last);break;}
        if(h.y>=0.){f=u.y-amount*h.y/max(.0001,h.y-h.x);break;}
        if(h.z>=0.){f=u.z-amount*h.z/max(.0001,h.z-h.y);break;}
        if(h.w>=0.){f=u.w-amount*h.w/max(.0001,h.w-h.z);break;}
        last=h.w;
    }"#;

const STONE: &str = r#"for(var i=1;i<=stoneSteps();i++){
        let step=f32(i)/f32(stoneSteps());
        let y=step+stoneHeight(start+step*dir,w,lod)-1.;
        if(y>=0.){
            t=mix(lo,step,clamp(-dh/(y-dh+.00001),.0,1.));
            break;
        }
        lo=step;dh=y;
    }"#;
const STONE_PAIR: &str = r#"for(var i=1;i<=stoneSteps();i+=2){
        let step=f32(i)/f32(stoneSteps());let other=f32(i+1)/f32(stoneSteps());
        let y=step+stoneHeight(start+step*dir,w,lod)-1.;
        let z=other+stoneHeight(start+other*dir,w,lod)-1.;
        if(y>=0.){t=mix(lo,step,clamp(-dh/(y-dh+.00001),.0,1.));break;}
        if(z>=0.){t=mix(step,other,clamp(-y/(z-y+.00001),.0,1.));break;}
        lo=other;dh=z;
    }"#;
