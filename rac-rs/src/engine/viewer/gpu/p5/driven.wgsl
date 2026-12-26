// One work item per ordered (material, placement). A zero instance count
// preserves the order of coplanar pieces without atomics or a CPU count read.
struct Frame { side:array<vec4f,4>, eye:vec4f, vp:mat4x4f, flags:vec4f };
struct Item {
    group_sphere:vec4f,
    box_center:vec4f, // w = run maximum distance
    extent:vec4f,     // w = run switch to retained original
    bands:vec4f,      // middle and far box distances, group middle, mode
    info:vec4u,       // first instance, min density, max density, ordinary count
    ranges:vec4u,     // ordinary first, middle first/count, far first
    tail:vec4u,       // far count
}
struct Command { count:u32, instances:u32, first:u32, base:i32, slot:u32 };
@group(0) @binding(0) var<uniform> frame:Frame;
@group(0) @binding(1) var<storage,read> items:array<Item>;
@group(0) @binding(2) var<storage,read_write> args:array<Command>;
@group(0) @binding(3) var<storage,read> prior:array<f32>;
fn hidden(c:vec3f,e:vec3f)->bool{
    if(frame.flags.x==0.){return false;}
    var lo=vec2f(1.);
    var hi=vec2f(-1.);
    var closest=1.;
    for(var n=0u;n<8u;n++){
        let p=c+select(-e,e,(vec3u(n)&vec3u(1u,2u,4u))!=vec3u(0u));
        let clip=frame.vp*vec4f(p,1.);
        if(clip.w<=1. || clip.z<0.){return false;}
        let q=clip.xyz/clip.w;
        lo=min(lo,q.xy);hi=max(hi,q.xy);closest=min(closest,q.z);
    }
    let a=vec2f(1280.,720.)+vec2f(lo.x,-hi.y)*vec2f(1280.,720.)-3.;
    let b=vec2f(1280.,720.)+vec2f(hi.x,-lo.y)*vec2f(1280.,720.)+3.;
    if(any(a<vec2f(0.)) || any(b>=vec2f(2560.,1440.)) || any(b-a>vec2f(160.))){return false;}
    for(var y=u32(a.y)/16u;y<=u32(b.y)/16u;y++){
        for(var x=u32(a.x)/16u;x<=u32(b.x)/16u;x++){
            if(prior[y*160u+x]+.00004>=closest){return false;}
        }
    }
    return true;
}
@compute @workgroup_size(64)
fn classify(@builtin(global_invocation_id) tid:vec3u) {
    let i=tid.x;
    if(i>=arrayLength(&items)){return;}
    let r=items[i];
    let level=u32(frame.eye.w);
    var live=level>=r.info.y && level<=r.info.z;
    let dist=distance(frame.eye.xyz,r.group_sphere.xyz);
    let skin=dist-r.group_sphere.w;
    // The counterpart of a retained original must make the identical decision.
    let original=skin>r.extent.w;
    live=live && (original==(r.bands.w==1.)) && dist<=r.box_center.w+r.group_sphere.w;
    for(var k=0u;k<4u && live;k++){
        let p=frame.side[k];
        let h=dot(abs(p.xyz),r.extent.xyz);
        let margin=.02+.00001*(abs(p.w)+dot(abs(r.box_center.xyz),vec3f(1.))+h);
        live=dot(p.xyz,r.group_sphere.xyz)+p.w>=-r.group_sphere.w-.002 &&
             dot(p.xyz,r.box_center.xyz)+p.w>=-h-margin;
    }
    if(live && hidden(r.box_center.xyz,r.extent.xyz)){live=false;}
    var start=r.ranges.x;
    var n=r.info.w;
    if(live && !original){
        let q=max(abs(frame.eye.xyz-r.box_center.xyz)-r.extent.xyz,vec3f(0.));
        let ds=dot(q,q);
        if(ds>r.bands.y*r.bands.y){
            start=r.ranges.w;
            n=r.tail.x;
        }else if(ds>r.bands.x*r.bands.x || skin>r.bands.z){
            start=r.ranges.y;
            n=r.ranges.z;
        }
    }
    args[i]=Command(n,select(0u,1u,live && n!=0u),start,0,r.info.x);
}
