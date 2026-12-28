// Tiled source as in tiles.wgsl. For a partial update the high bit of
// the joint count selects a packed workgroup map after the last matrix.
@group(0) @binding(0) var<storage,read> body:array<u32>;
@group(0) @binding(1) var<storage,read> job:array<vec4f>;
@group(0) @binding(2) var<storage,read_write> poses:array<vec2f>;

@compute @workgroup_size(64) fn bend(@builtin(workgroup_id) g:vec3u,
                                    @builtin(local_invocation_index) lane:u32) {
    let head=bitcast<vec4u>(job[0]);
    let limit=head.z&0x7fffffffu;
    var tile=g.x;
    if(limit!=head.z) {
        let entry=bitcast<vec4u>(job[1u+3u*limit+(g.x>>2u)]);
        tile=entry[g.x&3u];
    }
    let first=tile*64u;
    let v=first+lane;
    if(v>=head.y){return;}
    let width=min(64u,head.y-first);
    let at=first*10u+lane;
    let p=vec4f(bitcast<f32>(body[at]),bitcast<f32>(body[at+width]),bitcast<f32>(body[at+2u*width]),1.);
    let n=vec3f(bitcast<f32>(body[at+3u*width]),bitcast<f32>(body[at+4u*width]),bitcast<f32>(body[at+5u*width]));
    let joints=body[at+9u*width];
    let count=joints>>24u;
    var a=vec3f(0.);
    var b=vec3f(0.);
    if(count>0u) {
        let w=bitcast<f32>(body[at+6u*width]);
        let j=(joints>>0u)&255u;
        if(!(w==0. || j>=limit)) {
            let r=1u+3u*j;
            let x=job[r];
            let y=job[r+1u];
            let z=job[r+2u];
            a+=w*vec3f(dot(x,p),dot(y,p),dot(z,p));
            b+=w*vec3f(dot(x.xyz,n),dot(y.xyz,n),dot(z.xyz,n));
        }
    }
    if(count>1u) {
        let w=bitcast<f32>(body[at+7u*width]);
        let j=(joints>>8u)&255u;
        if(!(w==0. || j>=limit)) {
            let r=1u+3u*j;
            let x=job[r];
            let y=job[r+1u];
            let z=job[r+2u];
            a+=w*vec3f(dot(x,p),dot(y,p),dot(z,p));
            b+=w*vec3f(dot(x.xyz,n),dot(y.xyz,n),dot(z.xyz,n));
        }
    }
    if(count>2u) {
        let w=bitcast<f32>(body[at+8u*width]);
        let j=(joints>>16u)&255u;
        if(!(w==0. || j>=limit)) {
            let r=1u+3u*j;
            let x=job[r];
            let y=job[r+1u];
            let z=job[r+2u];
            a+=w*vec3f(dot(x,p),dot(y,p),dot(z,p));
            b+=w*vec3f(dot(x.xyz,n),dot(y.xyz,n),dot(z.xyz,n));
        }
    }
    let unit=job[0].w;
    a=trunc(a/unit)*unit;
    let l=length(b);
    b=select(n,b/max(l,1e-30),l>0.);
    // vec2f has 8-byte storage stride, three pairs preserve PoseEntry.
    let o=(head.x+v)*3u;
    poses[o]=a.xy;
    poses[o+1u]=vec2f(a.z,b.x);
    poses[o+2u]=b.yz;
}
