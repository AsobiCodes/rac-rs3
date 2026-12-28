// Appended to the normal sun shader. The first dispatch runs the original
// vertex placement once per vertex in a complete posed slot. Its output
// is both the test input and the actual rasterizer input.
@group(0) @binding(3) var<storage, read> jobs: array<vec4u>;
@group(0) @binding(4) var<storage, read_write> clips: array<vec4f>;
@group(0) @binding(5) var<storage, read> source_ids: array<u32>;
@group(0) @binding(6) var<storage, read_write> kept_ids: array<u32>;
@group(0) @binding(7) var<storage, read_write> command: array<atomic<u32>>;

@compute @workgroup_size(128)
fn caster_project(@builtin(workgroup_id) g: vec3u, @builtin(local_invocation_index) lane: u32) {
    let run = jobs[1u + g.x];
    if lane < run.w {
        clips[run.x + lane] = sh_place(vec3f(0.), vec3f(0.), vec2u(run.y, run.z + lane));
    }
}

// Single-sample depth, orthographic projection only. Never reject a
// potentially clipped primitive. Leave 1/8 pixel for rasterizer snapping
// (at least four subpixel bits) and viewport arithmetic. For an isolated
// sample, a separating axis of the original triangle must also exclude
// the whole padded square. No winding, face or depth assumption.
fn caster_empty(a: vec4f, b: vec4f, c: vec4f) -> bool {
    let lo = min(a.xyz,min(b.xyz,c.xyz));
    let hi = max(a.xyz,max(b.xyz,c.xyz));
    if !(all(vec3f(a.w,b.w,c.w)==vec3f(1.)) &&
        all(lo>vec3f(-1.,-1.,0.)) && all(hi<vec3f(1.)) &&
        all(abs(a.xyz)<=vec3f(1.)) && all(abs(b.xyz)<=vec3f(1.)) && all(abs(c.xyz)<=vec3f(1.))) {
        return false;
    }
    // The viewport has an even side, so its translated and Y-reflected
    // sample lattice is still Z + 0.5 in both coordinates.
    let scale = f32(jobs[0].y) * 0.5;
    let first = ceil(lo.xy*scale - vec2f(0.625));
    let last = floor(hi.xy*scale - vec2f(0.375));
    if any(first > last) { return true; }
    if any(first != last) { return false; }
    let p = first + vec2f(0.5);
    let x = a.xy*scale-p;
    let y = b.xy*scale-p;
    let z = c.xy*scale-p;
    return caster_edge(x,y,z) || caster_edge(y,z,x) || caster_edge(z,x,y);
}

fn caster_edge(a: vec2f, b: vec2f, c: vec2f) -> bool {
    let n = vec2f(a.y-b.y,b.x-a.x);
    let k = 0.125*(abs(n.x)+abs(n.y)) + 0.0001;
    let v = vec3f(dot(n,a),dot(n,b),dot(n,c));
    return all(v > vec3f(k)) || all(v < vec3f(-k));
}

var<workgroup> total: atomic<u32>;
var<workgroup> begin_ids: u32;

@compute @workgroup_size(128)
fn caster_pack(@builtin(workgroup_id) g: vec3u, @builtin(local_invocation_index) lane: u32) {
    let run = jobs[jobs[0].x + g.x];
    var ids = vec3u(0);
    var keep = false;
    var rank = 0u;
    if lane < run.w {
        let i = run.x + lane*3u;
        ids = vec3u(source_ids[i], source_ids[i+1u], source_ids[i+2u]) - vec3u(run.y) + vec3u(run.z);
        keep = !caster_empty(clips[ids.x],clips[ids.y],clips[ids.z]);
        if keep { rank = atomicAdd(&total,3u); }
    }
    workgroupBarrier();
    if lane == 0u { begin_ids = atomicAdd(&command[0],atomicLoad(&total)); }
    workgroupBarrier();
    if keep {
        let i = begin_ids + rank;
        kept_ids[i] = ids.x;
        kept_ids[i+1u] = ids.y;
        kept_ids[i+2u] = ids.z;
    }
}
