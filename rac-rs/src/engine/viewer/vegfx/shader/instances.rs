//! Packed vegetation only. The compute pass reads this frame's grouped
//! instances in the same order as the vertex pass. The resulting attributes
//! keep contact, yaw and camera fade independent of the model's vertex count.
use super::WGSL;

pub(in crate::viewer::vegfx) const STRIDE: u64 = 96;
type Pair = (&'static str, &'static str);

const DATA: &str = r#"
struct PlantTransform {
    bend: vec4f,
    windYaw: vec4f,
    extent: vec4f,
    touchNX: vec4f,
    basisA: vec4f,
    basisB: vec4f,
}
struct PlantFrame { valid: vec4u, cells: array<PlantTransform> }
"#;

const PREPARE: &str = r#"
    let root = plantRoots[id.x];
    let ia = root.a;
    let ib = root.b;
    let eye = bitcast<vec3f>(plantOut.valid.yzw);
    let touch = veg_touch(ia.xyz);
    let d = distance(ia.xyz, eye);
    let f = veg_fade(d, veg.f.x, veg.f.y, ib.z);
    let widen = 1.0 + max(d - veg.f.x * 0.5, 0.0) / max(veg.f.x, 1.0) * veg.k.y;
    let height = ib.y * f * touch.z * smoothstep(0.8, 2.4, d);
    let th = min(length(touch.xy), 1.0) * 1.45;
    let bd = touch.xy / max(length(touch.xy), 1e-4);
    let mf = veg_fade(d, veg.f.z, veg.f.w, ib.z);
    let ms = ib.y * mix(0.15, 1.0, mf) * select(0.0, 1.0, mf > 0.0) * touch.z * smoothstep(1.0, 3.0, d);
    let lf = veg_fade(d, veg.l.x, veg.l.y, ib.z);
    let ls = ib.x * mix(0.35, 1.0, lf) * select(0.0, 1.0, lf > 0.0) * smoothstep(0.6, 2.0, d);
    // Only the leaf path consumes these basis vectors. Non-leaf inputs
    // may not have a normal, so avoid normalizing zero there.
    var n = vec3f(0.,0.,1.);
    if (any(root.d.xyz != vec3f(0.))) { n = normalize(root.d.xyz); }
    let up = select(vec3f(1.,0.,0.), vec3f(0.,0.,1.), abs(n.z) < 0.9);
    let a0 = normalize(cross(up,n));
    let b0 = cross(n,a0);
    let t1 = a0 * cos(ia.w) + b0 * sin(ia.w);
    let t2 = b0 * cos(ia.w) - a0 * sin(ia.w);
    plantOut.cells[id.x] = PlantTransform(vec4f(bd, th, height),
        vec4f(veg_wind(ia.xyz, ib.w), sin(ia.w), cos(ia.w)),
        vec4f(f, widen, ms, ls), vec4f(touch, n.x), vec4f(t1,n.y), vec4f(t2,n.z));
}
"#;

const YAW: &str = r#"
fn clumpYaw(v:vec2f, sc:vec2f) -> vec2f {
    let s = sc.x;
    let c = sc.y;
    return vec2f(c * v.x - s * v.y, s * v.x + c * v.y);
}
"#;
const INPUTS: &str = "
    @location(9) clBend:vec4f, @location(10) clWind:vec4f,
    @location(11) clSize:vec4f, @location(12) clTouch:vec4f,
    @location(13) clA:vec4f, @location(14) clB:vec4f, ";

fn entry(src: &str, name: &str, edits: &[Pair]) -> Option<String> {
    let prefix = format!("@vertex fn vs_veg_{name}(");
    let (_, tail) = src.split_once(&prefix)?;
    let (body, _) = tail.split_once("\n}")?;
    let mut out = format!("\n@vertex fn vs_clump_{name}({INPUTS}{body}\n}}\n");
    for &(old, new) in edits.iter().chain(&[
        ("let d = distance(ia.xyz, u.eye.xyz);", ""),
        ("veg_wind(ia.xyz, ib.w)", "clWind.xy"),
    ]) {
        if out.matches(old).count() != 1 { return None; }
        out = out.replacen(old, new, 1);
    }
    Some(out)
}

pub(in crate::viewer::vegfx) fn program(src: &str, uniforms: &str, step: &str, ops: &str)
    -> Option<(String, String)> {
    let fade = WGSL.get(WGSL.find("fn veg_fade(")?..)?.split_once("\n}")?.0;
    let kernel = step.split_once("    let center = plantRoots")?.0;
    let compute = [uniforms, DATA, fade, "\n}\n", kernel, PREPARE, ops].concat();
    let blade = entry(src, "blade", &[
        ("let f = veg_fade(d, veg.f.x, veg.f.y, ib.z);", "let f = clSize.x;"),
        ("let widen = 1.0 + max(d - veg.f.x * 0.5, 0.0) / max(veg.f.x, 1.0) * veg.k.y;", "let widen = clSize.y;"),
        ("let touch = veg_touch(ia.xyz);", ""),
        ("var height = ib.y * f * touch.z * smoothstep(0.8, 2.4, d);", "var height = clBend.w;"),
        ("let th = min(length(touch.xy), 1.0) * 1.45;", "let th = clBend.z;"),
        ("let bd = touch.xy / max(length(touch.xy), 1e-4);", "let bd = clBend.xy;"),
        ("veg_yaw(root * ib.x, ia.w)", "clumpYaw(root * ib.x, clWind.zw)"),
        ("veg_yaw(l, ia.w)", "clumpYaw(l, clWind.zw)"),
    ])?;
    let mesh = entry(src, "mesh", &[
        ("let f = veg_fade(d, veg.f.z, veg.f.w, ib.z);", ""),
        ("let touch = veg_touch(ia.xyz);", "let touch = clTouch.xyz;"),
        ("var s = ib.y * mix(0.15, 1.0, f) * select(0.0, 1.0, f > 0.0) * touch.z * smoothstep(1.0, 3.0, d);", "var s = clSize.z;"),
        ("veg_yaw(p.xy * s, ia.w)", "clumpYaw(p.xy * s, clWind.zw)"),
    ])?;
    let leaf = entry(src, "leaf", &[
        ("let f = veg_fade(d, veg.l.x, veg.l.y, ib.z);", ""),
        ("let s = ib.x * mix(0.35, 1.0, f) * select(0.0, 1.0, f > 0.0) * smoothstep(0.6, 2.0, d);", "let s = clSize.w;"),
        ("let n = normalize(id.xyz);", "let n = vec3f(clTouch.w, clA.w, clB.w);"),
        ("let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(n.z) < 0.9);", ""),
        ("let a0 = normalize(cross(up, n));", ""),
        ("let b0 = cross(n, a0);", ""),
        ("let t1 = a0 * cos(ia.w) + b0 * sin(ia.w);", "let t1 = clA.xyz;"),
        ("let t2 = b0 * cos(ia.w) - a0 * sin(ia.w);", "let t2 = clB.xyz;"),
    ])?;
    Some(([src, YAW, &blade, &mesh, &leaf].concat(), compute))
}
