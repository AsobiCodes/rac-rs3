//! A point burst can arrive through more than one live light producer.
//! Keep both records. Only the result of an identical visibility query in
//! the same invocation may be shared. No state survives a call to flashes.
use super::{BASE, EmissiveShape, flashes};

fn mode() -> f32 {
    let m = crate::programs::geology::tuned("burst_rays", 0.);
    if m > 0.5 && ["RAC_WGSL_DIR", "RAC_E28_TAP", "RAC_R10_TAP", "RAC_R10_FLASH_Z",
                   "RAC_LAMP_QUEUE", "RAC_LIGHT_CACHE"]
        .iter().all(|key| std::env::var_os(key).is_none())
    {
        m
    } else {
        0.
    }
}

// Use the encoded position, radius and complete span (including the sign
// of every zero and the exact soft width). Dye is deliberately NOT a key:
// each record still has its own visibility threshold and colour response.
fn point(row: &[f32]) -> bool {
    row[3] > 0. && row[7] > 0. && row[11] > 0. && row[8..11] == [0.; 3]
        && row.iter().all(|v| v.is_finite())
}

fn pair(rows: &[[f32; 12]]) -> Option<(usize, usize)> {
    let mut best = None;
    let mut reach = 0.;
    for (i, a) in rows.iter().enumerate() {
        if a[3] <= reach || !point(a) { continue; }
        for (j, b) in rows.iter().enumerate().skip(i + 1) {
            if a[3].to_bits() != b[3].to_bits() || !point(b) { continue; }
            if [0, 1, 2, 8, 9, 10, 11].iter().all(|&k| a[k].to_bits() == b[k].to_bits()) {
                best = Some((i, j));
                reach = a[3];
                break;
            }
        }
    }
    best
}

pub(super) fn write(dst: &mut [f32], shapes: &[EmissiveShape]) {
    // Called after flashes::record drains the actual rows, before the area
    // strip count tag. flash_span's optional fraction is not a light.
    dst[BASE + 1..BASE + 3].fill(0.);
    let m = mode();
    if m == 0. { return; }
    let count = dst[flashes::BASE - 1];
    if !(0.0..(flashes::MAX_DYNAMIC_LIGHTS + 1) as f32).contains(&count) { return; }
    let n = count as usize;
    let rows = dst[flashes::BASE..flashes::BASE + 12*n].as_chunks::<12>().0;
    let winner = pair(rows);
    if m > 1.5 && std::env::var("RAC_TEST_WINDOW").as_deref() == Ok("hidden") {
        // Per-renderer upload ordinal in the spare w word, never a GPU
        // counter. Candidate counts do not claim a pixel actually traced.
        let frame = dst[BASE + 3] + 1.;
        let spheres = shapes.iter().filter(|s| s.a == s.b).count();
        let points = rows.iter().filter(|r| point(*r)).count();
        let radius = winner.map_or(0., |(i, _)| rows[i][3]);
        eprintln!("burst inputs: upload={frame} shapes={} spheres={spheres} lights={n} points={points} candidate={winner:?} radius={radius}", shapes.len());
        dst[BASE + 3] = frame;
    }
    if let Some((first, second)) = winner {
        // i is a vec4 index in WGSL. One-based so zero cannot match.
        dst[BASE + 1] = (3*first + 1) as f32;
        dst[BASE + 2] = (3*second + 1) as f32;
    }
}

pub(super) fn shader(src: &mut String, shapes: bool) {
    if mode() == 0. || src.contains("fn e28row(") || src.contains("var shadowRay:ray_query;") {
        return;
    }
    if shapes { sphere(src); }
    if let Some(code) = share(src, shapes) { *src = code; }
}

fn sphere(src: &mut String) {
    let Some(a) = src.find("fn fxSpec(") else { return };
    let Some(b) = src[a..].find("\n}").map(|n| n+a) else { return };
    let body = src[a..b].replace("\r\n", "\n");
    if body.matches(SWEPT).count() != 1 { return; }
    src.replace_range(a..b, &body.replacen(SWEPT, SPHERE, 1));
}

// For coincident endpoints ab, axis and lateral are all zero. The same
// axial rejection remains, as do the run breaks, peak selection and query.
const SWEPT: &str = r#"   let ab=b.xyz-a.xyz;
   let start=a.xyz-p;
   let axis=dot(ray,ab);
   let z=dot(ray,start);
   let lateral=ab-axis*ray;
   let offset=start-z*ray;
   // Closest point to the mirror ray, with the axial interval clipped.
   var u=saturate(-dot(offset,lateral)/max(1e-12,dot(lateral,lateral)));
   if(min(z,z+axis)<=0. || max(z,z+axis)>=75.){
    if(max(z,z+axis)<=0. || min(z,z+axis)>=75.){continue;}
    let ends=(vec2f(.0001,74.9999)-z)/axis;
    u=saturate(clamp(u,min(ends.x,ends.y),max(ends.x,ends.y)));
   }
   let h=start+u*ab;
   let along=z+u*axis;
   if(along<=0. || along>=75.){continue;}
   let miss=offset+u*lateral;"#;

const SPHERE: &str = r#"   let start=a.xyz-p;
   let z=dot(ray,start);
   let offset=start-z*ray;
   let burstSphere=all(a.xyz==b.xyz);
   var h=start;
   var along=z;
   var miss=offset;
   if(!burstSphere){
    let ab=b.xyz-a.xyz;
    let axis=dot(ray,ab);
    let lateral=ab-axis*ray;
    var u=saturate(-dot(offset,lateral)/max(1e-12,dot(lateral,lateral)));
    if(min(z,z+axis)<=0. || max(z,z+axis)>=75.){
     if(max(z,z+axis)<=0. || min(z,z+axis)>=75.){continue;}
     let ends=(vec2f(.0001,74.9999)-z)/axis;
     u=saturate(clamp(u,min(ends.x,ends.y),max(ends.x,ends.y)));
    }
    h=start+u*ab;
    along=z+u*axis;
    miss=offset+u*lateral;
   }
   if(along<=0. || along>=75.){continue;}"#;

// Keep the original query implementation, changing only its result type.
// 0 = did not trace, 1 = traced clear, 2 = traced blocked. A missing first
// mask bit, weak dye, culled light or short ray cannot answer a later one.
fn share(src: &str, shapes: bool) -> Option<String> {
    const CALL: &str = "if(fxBlocked(pos,n,w,seg.w)){continue;}";
    const SPACE: &str = "mk:array<vec4f,4>,space:array<vec4f,6>";
    let vis = include_str!("../../fx_visibility.wgsl").trim();
    if src.matches(vis).count() != 1 || src.matches("fxBlocked(").count() != 2
        || src.matches(SPACE).count() != 1 || src.matches("fn flashes(").count() != 1
        || !vis.contains("width:f32)->bool {") || !vis.contains("if end<=.003 {return false;}")
        || !vis.contains("return rayQueryGetCommittedIntersection(&blocker).kind!=0u;")
    {
        return None;
    }
    let (_, body) = src.split_once("fn flashes(")?;
    let (header, block) = body.split_once('{')?;
    let (light, _) = block.split_once("\n}")?;
    if !header.contains("pos:vec3f,n:vec3f,") || light.matches(CALL).count() != 1
        || !light.contains("let sourceSpan=cam.flash[i+2u];let seg=vec4f(sourceSpan.xyz,abs(sourceSpan.w));")
        || !light.contains("let src=cam.flash[i];") || !light.contains("let delta=src.xyz-pos;")
        || !light.contains("let t=clamp(-dot(delta,seg.xyz)/max(.000001,dot(seg.xyz,seg.xyz)),-1.,1.);")
        || !light.contains("w=delta+t*seg.xyz;") || !light.contains("if(sourceSpan.w>0.){")
        || !light.contains("if(max(incident.r,max(incident.g,incident.b))<.00012){continue;}")
    {
        return None;
    }
    let mut out = src.to_owned();
    // The host allocates the shape suffix even when it chooses the shader
    // with no fxSpec. Expose just its first row on that entry. A padded
    // fixture already exposes the same row without changing its layout.
    let hint = if shapes && src.contains(&format!("{SPACE},fxCount:vec4f,")) {
        "cam.fxCount.yz"
    } else if !shapes && src.contains(&format!("{SPACE}}}")) {
        out = out.replacen(SPACE, &format!("{SPACE},fxCount:vec4f"), 1);
        "cam.fxCount.yz"
    } else if !shapes && src.contains(&format!("{SPACE},l01Pad:array<vec4f,201>,")) {
        "cam.l01Pad[0].yz"
    } else {
        return None;
    };
    let trace = vis.replace("fn fxBlocked(", "fn burstTrace(")
        .replace("width:f32)->bool {", "width:f32)->u32 {")
        .replace("if end<=.003 {return false;}", "if end<=.003 {return 0u;}")
        .replace("return rayQueryGetCommittedIntersection(&blocker).kind!=0u;",
                 "return select(1u,2u,rayQueryGetCommittedIntersection(&blocker).kind!=0u);");
    let opening = format!("fn flashes({header}{{");
    let begin = format!("{opening}\n let burstPair=vec2u({hint});var burstSaved=0u;");
    Some(out.replacen(vis, &trace, 1).replacen(&opening, &begin, 1).replacen(CALL, REUSE, 1))
}

const REUSE: &str = r#"var burstHit=burstSaved;
    if(burstHit==0u || i+1u!=burstPair.y){
     burstHit=burstTrace(pos,n,w,seg.w);
     if(i+1u==burstPair.x){burstSaved=burstHit;}
    }
    if(burstHit==2u){continue;}"#;
