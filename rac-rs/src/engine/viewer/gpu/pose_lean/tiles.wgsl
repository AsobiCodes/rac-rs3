// One body bent on the card into the props' pose buffer: the sums of formats/anim/weighted.rs `skin_vertex`.
@group(0) @binding(0) var<storage,read> body:array<u32>;          // 10 words a vertex: place, normal, three weights, joints
@group(0) @binding(1) var<storage,read> job:array<vec4f>;         // [0] = first entry, vertices, joints (as bits), unit; then three rows a joint
@group(0) @binding(2) var<storage,read_write> poses:array<f32>;   // gpuskin.rs PoseEntry
@compute @workgroup_size(64) fn bend(@builtin(global_invocation_id) id:vec3u) {
    let head=bitcast<vec4u>(job[0]);
    if (id.x>=head.y) {return;}
    let lane=id.x&63u;
    let first=id.x-lane;
    let width=min(64u,head.y-first);
    let at=first*10u+lane;
    let p=vec4f(bitcast<f32>(body[at]),bitcast<f32>(body[at+1u*width]),bitcast<f32>(body[at+2u*width]),1.);
    let n=vec3f(bitcast<f32>(body[at+3u*width]),bitcast<f32>(body[at+4u*width]),bitcast<f32>(body[at+5u*width]));
    let joints=body[at+9u*width];
    var a=vec3f(0.);
    var b=vec3f(0.);
    for (var k=0u;k<(joints>>24u);k++) {
        let w=bitcast<f32>(body[at+(6u+k)*width]);
        let j=(joints>>(8u*k))&255u;
        if (w==0. || j>=head.z) {continue;}
        let r=1u+3u*j;
        a+=w*vec3f(dot(job[r],p),dot(job[r+1u],p),dot(job[r+2u],p));
        b+=w*vec3f(dot(job[r].xyz,n),dot(job[r+1u].xyz,n),dot(job[r+2u].xyz,n));
    }
    let unit=job[0].w;
    a=trunc(a/unit)*unit;
    let l=length(b);
    b=select(n,b/max(l,1e-30),l>0.);
    let o=(head.x+id.x)*6u;
    poses[o]=a.x;poses[o+1u]=a.y;poses[o+2u]=a.z;
    poses[o+3u]=b.x;poses[o+4u]=b.y;poses[o+5u]=b.z;
}
