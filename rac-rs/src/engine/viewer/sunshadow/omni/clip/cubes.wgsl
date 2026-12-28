// Each job owns a 128-triangle block of one posed stream draw. The same
// block may occur on several faces. Only the host's listed faces have rows.
struct PropInst {
    m0: vec4f, m1: vec4f, m2: vec4f, m3: vec4f,
    light: vec4f, tint: vec4f, ptint: vec4f, a: vec4f, k: vec4u,
}
@group(0) @binding(0) var<storage, read> instances: array<PropInst>;
@group(0) @binding(1) var<storage, read> poses: array<f32>;
@group(0) @binding(2) var<storage, read> indices: array<u32>;
@group(0) @binding(3) var<storage, read> jobs: array<vec4u>;
@group(0) @binding(4) var<storage, read> data: array<vec4u>;
@group(0) @binding(5) var<storage, read> eyes: array<vec4f>;
@group(0) @binding(6) var<storage, read_write> dest: array<u32>;

var<workgroup> lows: array<vec3f, 128>;
var<workgroup> highs: array<vec3f, 128>;
const WIDE: f32 = 1e12;

// Same operations as fetch.rs. The fourth component encloses differences
// in rounding between vertex fetch and compute, including cancellation in
// the prop matrix. A bad vertex widens its whole triangle to include all
// supported face origins. No normal is needed when sh_grow is zero.
fn posed_vertex(id: u32, inst: PropInst, actor: bool) -> vec4f {
    if (id >= arrayLength(&poses) / 6u || id < inst.k.z || id - inst.k.z >= inst.k.w) {
        return vec4f(0., 0., 0., WIDE);
    }
    let i = id * 6u;
    let q = vec3f(poses[i], poses[i+1u], poses[i+2u]);
    // Exclude extreme operands even when their products would cancel.
    if (!all(abs(q) <= vec3f(1e6))) { return vec4f(0., 0., 0., WIDE); }
    let offset = inst.m3.xyz;
    var pos = q + offset;
    var mag = abs(q) + abs(offset);
    if (!actor) {
        let a = q * inst.a.x;
        let x = inst.m0.xyz * a.x;
        let y = inst.m1.xyz * a.y;
        let z = inst.m2.xyz * a.z;
        pos = x + y + z + offset;
        mag = abs(x) + abs(y) + abs(z) + abs(offset);
    }
    if (!all(mag <= vec3f(131072.)) || !all(abs(pos) <= vec3f(65536.))) {
        return vec4f(0., 0., 0., WIDE);
    }
    // More than 64 f32 epsilons on the absolute sum before cancellation.
    return vec4f(pos, .000008 * max(mag.x, max(mag.y, mag.z)));
}

// Each set of four inputs belongs to one lane. Its first entry becomes
// the result. All 128 lanes reach every barrier in clip_faces.
fn reduce_four(lane: u32, step_size: u32) {
    if (lane < step_size) {
        let b = lane + step_size;
        let c = b + step_size;
        let d = c + step_size;
        lows[lane] = min(min(lows[lane], lows[b]), min(lows[c], lows[d]));
        highs[lane] = max(max(highs[lane], highs[b]), max(highs[c], highs[d]));
    }
}

// omni::face order +X,-X,+Y,-Y,+Z,-Z. Depth clipping starts at near.
// Each side requires .97 * signed lateral <= depth. Compare maximum
// possible depth with the smallest lateral magnitude on each axis.
// Both are relaxed bounds over every point of the triangle block.
fn outside_face(face: u32, lo: vec3f, hi: vec3f) -> bool {
    if (face >= arrayLength(&eyes)) { return false; }
    let eye = eyes[face];
    if (!(eye.w > 0. && eye.w <= 8192.) || !all(abs(eye.xyz) <= vec3f(65536.))) {
        return false;
    }
    let axis = (face % 6u) / 2u;
    let a = lo - eye.xyz;
    let b = hi - eye.xyz;
    let depth = select(b[axis], -a[axis], (face & 1u) != 0u);
    let gap = max(max(a, -b), vec3f(0.));
    let side = max(gap.yzx, gap.zxy);
    // Clip-space products round before the eye subtraction. Include the
    // absolute coordinates and near term (far/(far-near) is in [1,2]).
    // Widen the side planes too, and leave the far plane to rasterization.
    let scale = max(abs(lo), abs(hi)) + abs(eye.xyz);
    let pad = .0078125 + .000008 * (eye.w + max(scale.x, max(scale.y, scale.z)));
    return depth + pad < max(eye.w, .968 * side[axis]);
}

@compute @workgroup_size(128)
fn clip_faces(@builtin(workgroup_id) g: vec3u, @builtin(local_invocation_index) lane: u32) {
    let job = jobs[g.x];
    let row = data[job.x];
    let kind = data[job.x + 1u].x;
    let skip = job.y * 384u;
    let first = row.z + skip;
    let count = min(384u, row.w - skip);
    let local = lane * 3u;
    var lo = vec3f(WIDE);
    var hi = vec3f(-WIDE);
    if (local < count) {
        lo = vec3f(-WIDE);
        hi = vec3f(WIDE);
        if (row.x < arrayLength(&instances) && first <= arrayLength(&indices) &&
            count <= arrayLength(&indices) - first && local + 2u < count) {
            let inst = instances[row.x];
            let tag = inst.k.x & 0x1ffu;
            let actor = kind == 1u;
            let prop = kind == 0u && (tag == 1u || tag == 4u);
            if ((actor && tag == 2u) || (prop && abs(inst.a.x) <= 1e6 &&
                all(abs(inst.m0.xyz) <= vec3f(1e6)) && all(abs(inst.m1.xyz) <= vec3f(1e6)) &&
                all(abs(inst.m2.xyz) <= vec3f(1e6)))) {
                let i = first + local;
                // The signed base_vertex is carried as its raw u32 bits.
                // Unsigned addition wraps just as it does for the indexed draw.
                let a = posed_vertex(indices[i] + row.y, inst, actor);
                let b = posed_vertex(indices[i+1u] + row.y, inst, actor);
                let c = posed_vertex(indices[i+2u] + row.y, inst, actor);
                let pad = vec3f(max(a.w, max(b.w, c.w)));
                lo = min(a.xyz, min(b.xyz, c.xyz)) - pad;
                hi = max(a.xyz, max(b.xyz, c.xyz)) + pad;
            }
        }
    }
    lows[lane] = lo;
    highs[lane] = hi;
    workgroupBarrier();
    reduce_four(lane, 32u);
    workgroupBarrier();
    reduce_four(lane, 8u);
    workgroupBarrier();
    reduce_four(lane, 2u);
    workgroupBarrier();

    if (lane >= 24u) { return; }
    let base = data[job.x + 2u + lane / 4u][lane % 4u];
    if (base == 0xffffffffu) { return; }
    if (outside_face(lane, min(lows[0], lows[1]), max(highs[0], highs[1]))) { return; }
    // The host pre-zeroes only the expanded rows. Every surviving
    // (face,block) pair writes its original command at a unique offset.
    let at = (base + job.y) * 5u;
    dest[at] = count;
    dest[at+1u] = 1u;
    dest[at+2u] = first;
    dest[at+3u] = row.y;
    dest[at+4u] = row.x;
}
