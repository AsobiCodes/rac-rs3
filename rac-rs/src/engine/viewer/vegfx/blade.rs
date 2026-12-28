//! Dedicated Lush blade vertex entry. All decisions shared by a clump
//! come from the same camera and uniforms that the vertex pass reads.
//! Burn depends on the individual root. It always stays with the vertex.
use super::shader;

pub(super) const CELLS: &str = r#"
struct PlantData { bend: vec4f, windYaw: vec4f, extent: vec4f }
struct PlantFrame { valid: vec4u, cells: array<PlantData> }
"#;
const PREPARE: &str = r#"
    let ia = plantRoots[id.x].a;
    let ib = plantRoots[id.x].b;
    let eye = bitcast<vec3f>(plantOut.valid.yzw);
    let touch = veg_touch(ia.xyz);
    let d = distance(ia.xyz, eye);
    let f = veg_fade(d, veg.f.x, veg.f.y, ib.z);
    let widen = 1.0 + max(d - veg.f.x * 0.5, 0.0) / max(veg.f.x, 1.0) * veg.k.y;
    let height = ib.y * f * touch.z * smoothstep(0.8, 2.4, d);
    let th = min(length(touch.xy), 1.0) * 1.45;
    let bd = touch.xy / max(length(touch.xy), 1e-4);
    plantOut.cells[id.x] = PlantData(vec4f(bd, th, height),
        vec4f(veg_wind(ia.xyz, ib.w), sin(ia.w), cos(ia.w)), vec4f(f, widen, 0., 0.));
}
"#;
const LOAD: &str = r#"
@group(3) @binding(2) var<storage, read> plantFrame: PlantFrame;
fn plantYaw(v:vec2f, sc:vec2f) -> vec2f {
    let s = sc.x;
    let c = sc.y;
    return vec2f(c * v.x - s * v.y, s * v.x + c * v.y);
}
"#;

pub(super) fn program(src:&str, uniforms:&str, step:&str, ops:&str) -> Option<(String, String)> {
    let wg = shader::WGSL;
    let fade = wg.get(wg.find("fn veg_fade(")?..)?.split_once("\n}")?.0;
    let kernel = step.split_once("    let center = plantRoots")?.0;
    let compute = [uniforms, CELLS, fade, "\n}\n", kernel, PREPARE, ops].concat();
    let at = src.find("@vertex fn vs_veg_blade(")?;
    let mut entry = src[at..].split_once("\n}")?.0.to_owned();
    for (old, new) in [
        ("vs_veg_blade(", "vs_veg_packed(@builtin(instance_index) plantIndex:u32, "),
        ("let d = distance(ia.xyz, u.eye.xyz);", "let cell = plantFrame.cells[plantIndex];"),
        ("let f = veg_fade(d, veg.f.x, veg.f.y, ib.z);", "let f = cell.extent.x;"),
        ("let widen = 1.0 + max(d - veg.f.x * 0.5, 0.0) / max(veg.f.x, 1.0) * veg.k.y;", "let widen = cell.extent.y;"),
        ("let touch = veg_touch(ia.xyz);", ""),
        ("var height = ib.y * f * touch.z * smoothstep(0.8, 2.4, d);", "var height = cell.bend.w;"),
        ("let th = min(length(touch.xy), 1.0) * 1.45;", "let th = cell.bend.z;"),
        ("let bd = touch.xy / max(length(touch.xy), 1e-4);", "let bd = cell.bend.xy;"),
        ("veg_wind(ia.xyz, ib.w)", "cell.windYaw.xy"),
        ("veg_yaw(root * ib.x, ia.w)", "plantYaw(root * ib.x, cell.windYaw.zw)"),
        ("veg_yaw(l, ia.w)", "plantYaw(l, cell.windYaw.zw)"),
    ] {
        if entry.matches(old).count() != 1 {return None;}
        entry = entry.replacen(old,new,1);
    }
    Some(([src,CELLS,LOAD,&entry,"\n}\n"].concat(), compute))
}
