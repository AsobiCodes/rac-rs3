// Match ReflectionCore. The host owns the storage binding and active count.
struct WfxCore {
    a_radius: vec4<f32>,
    b_kind: vec4<f32>,
    radiance: vec4<f32>,
}

// Unit direction, biased world-space origin. Return limit on miss or occlusion.
// Intersect the union of a finite cylinder and two balls. Inside fire emits
// immediately. Parallel, head-on and point sources require only the ball tests.
fn wfx_core_t(o: vec3<f32>, d: vec3<f32>, c: WfxCore, limit: f32) -> f32 {
    let v = c.b_kind.xyz - c.a_radius.xyz;
    let q = o - c.a_radius.xyz;
    let r2 = c.a_radius.w * c.a_radius.w;
    let vv = dot(v, v);
    let near_q = q - v * clamp(dot(v, q) / max(vv, 1e-12), 0.0, 1.0);
    if dot(near_q, near_q) <= r2 { return 0.0; }
    var t = limit;
    if vv > 1e-12 {
        let u = v * inverseSqrt(vv);
        let x = q - u * dot(q, u);
        let y = d - u * dot(d, u);
        let a = dot(y, y);
        let b = dot(x, y);
        let h = b*b - a * (dot(x, x) - r2);
        if a > 1e-8 && h >= 0.0 {
            let s = (-b - sqrt(h)) / a;
            let z = dot(q + s*d, v);
            if s > 0.0 && z >= 0.0 && z <= vv { t = min(t, s); }
        }
    }
    for (var i = 0u; i < 2u; i++) {
        let p = q - f32(i)*v;
        let b = dot(p, d);
        let delta = p - b*d;
        let h = r2 - dot(delta, delta);
        if h >= 0.0 && b < 0.0 { t = min(t, max(0.0, -b - sqrt(h))); }
        if vv <= 1e-12 { break; }
    }
    return t;
}
