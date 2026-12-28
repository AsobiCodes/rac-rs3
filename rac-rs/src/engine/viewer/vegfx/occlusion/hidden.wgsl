// Same-frame reverse depth. Every texel of every touched tile must win.
// A hole or an invalid winner makes the whole tile unable to hide anything.
struct Instance { a:vec4u, b:vec4u, c:vec4u, d:vec4u }
struct Args { indices:u32, instances:u32, first:u32, base:i32, offset:u32 }
@group(0) @binding(0) var winners:texture_depth_2d;
@group(0) @binding(1) var<uniform> transfer:array<vec4f,8>;
@group(0) @binding(2) var<storage,read_write> tiles:array<f32>;
@group(0) @binding(3) var<storage,read> jobs:array<vec4u>;
@group(0) @binding(4) var<storage,read> plants:array<Instance>;
@group(0) @binding(5) var<storage,read_write> keep:array<u32>;
@group(0) @binding(6) var<storage,read_write> survivors:array<Instance>;
@group(0) @binding(7) var<storage,read_write> commands:array<Args>;

@compute @workgroup_size(8,8)
fn reduceDepth(@builtin(global_invocation_id) id:vec3u) {
    let dim=textureDimensions(winners,0);
    let lo=id.xy*8u;
    if(any(lo>=dim)){return;}
    let hi=min(lo+8u,dim);
    var z=1.;
    for(var y=lo.y;y<hi.y;y++){
        for(var x=lo.x;x<hi.x;x++){
            let v=textureLoad(winners,vec2i(i32(x),i32(y)),0);
            z=min(z,select(0.,v,v>0. && v<=1.));
        }
    }
    tiles[id.y*512u+id.x]=z;
}

fn data(i:u32)->vec4f {return bitcast<vec4f>(jobs[i]);}

// Enclose the untouched indexed model in a vertical cylinder. z centre
// offset, horizontal radius and half height. Negative radius means keep.
fn cylinder(p:Instance,j:u32)->vec3f {
    let a=bitcast<vec4f>(p.a);
    let b=bitcast<vec4f>(p.b);
    let d=bitcast<vec4f>(p.d);
    let shape=data(j+1u);
    let extra=data(j+2u);
    let eye=data(4u);
    let cfg=data(5u);
    let uncertain=vec3f(-1.);
    if(!(all(abs(a.xyz)<vec3f(8192.)) && abs(a.w)<=7. && b.x>=0. && b.x<=32.
        && b.z>=0. && b.z<=1. && abs(b.w)<=7.)){return uncertain;}
    if(extra.w>0.){
        let n=dot(d.xyz,d.xyz);
        if(!(n>=0.5 && n<=2.)){return uncertain;}
        // Leaf basis is orthonormal. Include the maximum tip wobble.
        let r=b.x*(extra.y+extra.z*(0.18*eye.w+0.036))*1.05+0.025;
        return vec3f(0.,r,r);
    }
    if(!(abs(d.w)<=32. && d.w<=0.5 && all(abs(d.xy)<vec2f(32.))
        && b.y>=0. && b.y<=32.)){return uncertain;}
    for(var i=0u;i<u32(cfg.z);i++){
        let region=data(6u+i);
        if(all(a.xy>=region.xy) && all(a.xy<=region.zw)){return uncertain;}
    }
    // f, near-camera shrink and touch.z <= 1. No contact or fire here.
    let widen=1.+max(distance(a.xyz,eye.xyz)+0.25-cfg.x*0.5,0.)/max(cfg.x,1.)*cfg.y;
    let wind=eye.w*extra.x;
    let r=(b.x*shape.x+b.y*(shape.y+wind)+shape.z*widen)*1.05+0.025;
    // dot(wind,wind)/max(height,.05) <= maximum height * windPerMetre^2
    let low= -0.5*b.y*wind*wind*1.05;
    let high=b.y*shape.w*1.05;
    return vec3f((low+high)*0.5-0.03,r,(high-low)*0.5+length(d.xy)*r+0.025);
}

fn span(row:vec4f,r:vec2f)->f32 {
    return length(row.xy)*r.x+abs(row.z)*r.y;
}

fn covered(p:Instance,j:u32)->bool {
    let c=cylinder(p,j);
    if(!(c.y>=0. && c.y<32. && c.z<32.)){return false;}
    let r=c.yz;
    let centre=vec4f(bitcast<vec4f>(p.a).xyz+vec3f(0.,0.,c.x),1.);
    let extent=abs(centre)+vec4f(r.x,r.x,r.y,0.);
    let xr=data(0u);
    let yr=data(1u);
    let zr=data(2u);
    let wr=data(3u);
    let w=dot(wr,centre);
    let dw=span(wr,r)+0.000004*(1.+dot(abs(wr),extent));
    if(!(w>dw+0.5)){return false;}
    let clip=vec2f(dot(xr,centre),-dot(yr,centre));
    let delta=vec2f(span(xr,r),span(yr,r))
        +0.000004*(vec2f(1.)+vec2f(dot(abs(xr),extent),dot(abs(yr),extent)));
    let low=min((clip-delta)/(w-dw),(clip-delta)/(w+dw));
    let high=max((clip+delta)/(w-dw),(clip+delta)/(w+dw));
    // Keep near/edge clumps. Project into Winner texel space. pad accounts
    // for the whole MSAA pixel and the merge's float-to-integer mapping.
    let dim=vec2f(textureDimensions(winners,0));
    let scale=transfer[0].yw;
    if(!(all(scale>vec2f(0.)) && all(scale<=vec2f(4.)))){return false;}
    let pad=scale+vec2f(2.);
    let left=(low*0.5+vec2f(0.5))*dim-pad;
    let right=(high*0.5+vec2f(0.5))*dim+pad;
    if(!(all(left>=vec2f(0.)) && all(right<dim) && all(right>=left))){return false;}
    let lo=vec2u(left)/8u;
    let hi=vec2u(right)/8u;
    if((hi.x-lo.x+1u)*(hi.y-lo.y+1u)>256u){return false;}
    var inverse=1.;
    for(var y=lo.y;y<=hi.y;y++){
        for(var x=lo.x;x<=hi.x;x++){
            inverse=min(inverse,tiles[512u*y+x]);
            if(inverse<=0.){return false;}
        }
    }
    // present.wgsl clamps shift to zero outside these strict limits.
    // Use the entire allowed shift interval, including rounding either
    // side of that branch. Lower bound is monotone for |k| > .001.
    let plane=transfer[7];
    if(!(plane.y< -0.01 && plane.z>=0. && plane.z<1.)){return false;}
    let least=inverse-0.00001-0.001*abs((inverse+plane.z)/plane.y);
    let depth=1.-least*(1.-0.0005)+0.000016;
    if(!(depth>0. && depth<1.)){return false;}

    // Test the whole cylinder against Z - depth*W. world_clip may
    // use either raw Z or a*W+k. Include both, with an absolute
    // cancellation allowance from the original full-size row products.
    let ww=dot(wr.xyz,wr.xyz);
    if(!(ww>=0.5 && ww<=2.)){return false;}
    let a=dot(zr.xyz,wr.xyz)/ww;
    let rebuilt=vec4f(a*wr.xyz,zr.w);
    let guard=0.000003*(1.+dot(abs(zr)+abs(wr),extent));
    let rawPlane=zr-depth*wr;
    let rebuiltPlane=rebuilt-depth*wr;
    return dot(rawPlane,centre)>span(rawPlane,r)+guard &&
           dot(rebuiltPlane,centre)>span(rebuiltPlane,r)+guard;
}

@compute @workgroup_size(64)
fn classify(@builtin(workgroup_id) g:vec3u,@builtin(local_invocation_index) lane:u32) {
    // Chunk records follow the 54 header and 3*512 model words.
    let chunk=jobs[1590u+g.x];
    if(lane>=chunk.z){return;}
    let k=chunk.y+lane;
    keep[k]=select(1u,0u,covered(plants[k],54u+chunk.x*3u));
}

var<workgroup> prefix:array<u32,64>;
// One group per source draw. Each lane owns consecutive source records.
// Inclusive prefix sums assign consecutive disjoint output ranges.
@compute @workgroup_size(64)
fn compact(@builtin(workgroup_id) g:vec3u,@builtin(local_invocation_index) lane:u32) {
    let job=jobs[54u+g.x*3u];
    let begin=job.x+job.y*lane/64u;
    let end=job.x+job.y*(lane+1u)/64u;
    var n=0u;
    for(var i=begin;i<end;i++){n+=keep[i];}
    prefix[lane]=n;
    workgroupBarrier();
    for(var step=1u;step<64u;step*=2u){
        var add=0u;
        if(lane>=step){add=prefix[lane-step];}
        workgroupBarrier();
        prefix[lane]+=add;
        workgroupBarrier();
    }
    var dest=job.x+prefix[lane]-n;
    for(var i=begin;i<end;i++){
        if(keep[i]!=0u){
            survivors[dest]=plants[i];
            dest++;
        }
    }
    // The vertex instance binding is already sliced to job.x.
    if(lane==63u){commands[g.x]=Args(job.w,prefix[63],job.z,0,0u);}
}
