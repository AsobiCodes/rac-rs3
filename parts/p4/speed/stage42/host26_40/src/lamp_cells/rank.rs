//! A subcell can exclude weak sources from the shadow-ordering pass
//! without removing them from the colour loop. Entries still address
//! the original ordered lamp IDs. Only the preceding word is new.
use super::{Lamp, Point, Row, extent};
use crate::programs::geology::tuned;
use std::collections::HashMap;

pub(crate) fn enabled() -> bool {
    tuned("lamp_rank_cells", 0.) > 0.5
        && tuned("lamp_span", 0.) <= 0.5 && tuned("visible_light", 0.) <= 0.5
        && ["RAC_E28_TAP", "RAC_WGSL_DIR", "RAC_LAMP_QUEUE", "RAC_LIGHT_CACHE",
            "RAC_R10_LAMP_Z"].iter().all(|k| std::env::var_os(k).is_none())
}

fn read(rows: &[Row], k: usize) -> Option<Lamp> {
    let lamp = Lamp::read(rows, k)?;
    // The mix is convex. A negative face code uses a smoothstep with
    // ordered edges. Avoid coincident edges for very narrow spotlights.
    let face = rows[k+3][3];
    if !(0.0..=1.0).contains(&face) && !(-4096.0..= -0.01).contains(&face) { return None; }
    (rows[k+2][3] >= 0.).then_some(lamp)
}

fn possible(l: &Lamp, centre: Point, half: f64, pad: f64) -> bool {
    let dd = l.distance_squared(centre, half, pad);
    // Allow absolute f32 error in the gate near its zero and relative
    // slack on the product. Even a maximum highlight and factor can
    // rate a source excluded here at most .0052 * 3.5 plus roundoff.
    let gate = (1. - dd / l.square + 0.000008).max(0.);
    l.energy * gate * gate >= 0.0052 * (dd + l.floor)
}

pub(super) fn build(words: &[u32], lights: &[u8], dim: f32, limit: usize) -> Option<Vec<u32>> {
    let rows = bytemuck::try_cast_slice::<u8, Row>(lights).ok()?;
    let a = *rows.get(1024)?;
    let b = *rows.get(1025)?;
    let side = extent(dim)?;
    if !matches!(side, 1|2|4|8|16) || a[3] < 0.1
        || a.iter().any(|v| !v.is_finite() || v.abs() > 100_000.) { return None; }
    let dims = [extent(b[0])?, extent(b[1])?, extent(b[2])?];
    let count = dims.iter().product::<usize>();
    let width = f64::from(a[3]) / side as f64;
    let magnitude = (0..3).map(|j| f64::from(a[j]).abs() + dims[j] as f64 * f64::from(a[3]))
        .fold(0., f64::max);
    if magnitude > 100_000. || count > 4_194_304 || count > words.len().min(limit) { return None; }
    let pad = 0.125 + 0.00002 * magnitude;
    let size = side.pow(3);
    let mut out = vec![0u32; count];
    let mut lamps = HashMap::<u32, Option<Lamp>>::new();
    let mut lists = HashMap::<Box<[u32]>, u32>::new();
    let (mut omitted, mut total) = (0u64, 0u64);
    for (i, &table) in words[..count].iter().enumerate() {
        if table == 0 { continue; }
        let cell = [i % dims[0], (i / dims[0]) % dims[1], i / (dims[0] * dims[1])];
        let base = out.len();
        if base + size > limit { return None; }
        out[i] = base as u32;
        out.resize(base + size, 0);
        let start = table as usize;
        for (j, &entry) in words.get(start..start+size)?.iter().enumerate() {
            let n = (entry & 31) as usize;
            if n == 0 { continue; }
            let sub = [j % side, (j / side) % side, j / (side * side)];
            let centre = std::array::from_fn(|k| f64::from(a[k]) + width * ((cell[k] * side + sub[k]) as f64 + 0.5));
            let addr = (entry >> 5) as usize;
            let ids = words.get(addr..addr+n)?;
            let mut key = [0u32; 32];
            key[0] = 0x8000_0000;
            for (slot, &id) in ids.iter().enumerate() {
                let lamp = lamps.entry(id).or_insert_with(|| read(rows, id as usize));
                if lamp.as_ref().is_none_or(|l| possible(l, centre, width * 0.5, pad)) {
                    key[0] |= 1u32 << slot;
                } else { omitted += 1; }
                key[slot+1] = id;
            }
            total += n as u64;
            // Sharing requires identical *ordered* IDs and mask. Duplicate
            // lamps within one list are deliberately retained.
            let slice = &key[..=n];
            let encoded = if let Some(&v) = lists.get(slice) { v } else {
                let addr = out.len() + 1;
                if addr > 0x07ff_ffff || addr + n > limit || lists.len() >= 262_144 { return None; }
                let v = ((addr as u32) << 5) | n as u32;
                out.extend_from_slice(slice);
                lists.insert(Box::from(slice), v);
                v
            };
            out[base+j] = encoded;
        }
    }
    if omitted == 0 { return None; }
    eprintln!("lamp rank cells: {omitted} of {total} rank references skipped, {} unique lists", lists.len());
    Some(out)
}

// Only near lamps with rating > .025 consult the ranking. A threshold
// below .019 always passes and gives known=1 (1.25 * .019 < .025).
// Removing such candidates therefore cannot affect any query or weight.
// All other ratings and the complete colour loop keep their original order.
pub(crate) fn shader(source: &str, code: &mut String) {
    const LOOP: &str = " for(var j=0u;j<q.y;j++){";
    if !source.contains("let dim=u32(cam.params[6].x);let sub=vec3u(fract(x)*f32(dim));")
        || !source.contains("return vec2u(table>>5u,table&31u);")
        || source.matches("cam.params[6].x").count() != 1
    { return; }
    let Some((rank, main)) = code.split_once("fn lamps(") else { return };
    for term in [
        LOOP, "let k=subcells[q.x+j];let a=room[k];let b=room[k+2];",
        "let c=a.xyz-pos;let vv=dot(b.xyz,b.xyz);let t=clamp(-dot(b.xyz,c)/max(.000001,vv),-1.,1.);",
        "let w=c+b.xyz*t;let r2=dot(w,w);let gate=1.-r2/(a.w*a.w);",
        "if(gate<=0.||r2<.0001){continue;}", "let e=room[k+1];", "let face=room[k+3];",
        "var cone=mix(1.,saturate(.19+.92*aim),face.w);",
        "if(face.w<0.){cone=smoothstep(inverseSqrt(1.+face.w*face.w),inverseSqrt(1.+.332*face.w*face.w),aim);}",
        "let power=e.w*gate*gate*cone/(r2+2.*b.w*b.w+.32*vv+.35);",
        "let factor=saturate((ndl+wrap)/(1.+wrap));",
        "let rating=power*(factor+min(2.5,lobe*max(fresnel.x,max(fresnel.y,fresnel.z))));",
    ] {
        if rank.matches(term).count() != 1 || main.matches(term).count() != 1 { return; }
    }
    for term in [
        "let q=lampList(pos);", "if(ordered && q.y>u32(most)){bar=lampBar(",
        "let near=rating>.025 && distance(pos,eye())<88.;",
        "if(ordered && near){faint=1.-smoothstep(.025,.065,rating);if(bar>0.){known=smoothstep(bar,bar*1.25,rating);}}",
        "if(rays<most && near && rating>bar){", "if(rating>bar && faint<1.)",
    ] {
        if main.matches(term).count() != 1 { return; }
    }
    *code = code.replacen(LOOP, CELLS, 1);
}

const CELLS: &str = r#" var rankCells=(1u<<q.y)-1u;
 if(fract(cam.params[6].x)==.125 && q.x>0u){
  let cellTag=subcells[q.x-1u];
  if((cellTag&0x80000000u)!=0u){rankCells&=cellTag;}
 }
 if(countOneBits(rankCells)<=u32(most)){return 0.;}
 while(rankCells!=0u){
  let j=firstTrailingBit(rankCells);
  rankCells&=rankCells-1u;"#;
