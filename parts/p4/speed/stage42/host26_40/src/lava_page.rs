//! Lava that a map has as plain, still ground (no water program, no scroll on the disc): its pages get a mark, and the lighting program of
//! that map draws them as a slow stream (lava_page.wgsl) and lets it shine on what stands beside it. The scan of the 26 story maps
//! (pages that lie on ground of the deadly kind 1 / 11) found only the two moons of map 11. RAC_TUNE lava_ground=0: the still picture.
use super::Data;

/// Mark in a page's `info.w`.
const MARK: f32 = -87.;
/// Map, keys of its lava pages in catalog.tsv, places of the streams.
const MAPS: [(u8, &[u32], &str); 1] = [(11, &[0x14, 0x17], include_str!("../lava_11.wgsl"))];

fn of(map: Option<u8>) -> Option<&'static (u8, &'static [u32], &'static str)> {
    MAPS.iter().find(|m| Some(m.0) == map).filter(|_| super::programs::geology::tuned("lava_ground", 1.) > 0.5)
}

pub(crate) fn mark(data: &mut Data, map: Option<u8>) {
    let Some((_, keys, _)) = of(map) else { return };
    let table = data.get("catalog.tsv").and_then(|t| std::str::from_utf8(t).ok()).unwrap_or("");
    let found: Vec<usize> = table.lines().enumerate()
        .filter(|(_, l)| l.split_whitespace().next().and_then(|k| u32::from_str_radix(k, 16).ok()).is_some_and(|k| keys.contains(&k)))
        .map(|(i, _)| i).collect();
    let mut done = 0;
    for page in found {
        if let Some(w) = data.get_mut("pages").and_then(|p| p.get_mut(32 * page + 12..32 * page + 16)) { w.copy_from_slice(&MARK.to_le_bytes()); done += 1; }
    }
    eprintln!("lava as ground: {done} of {} pages", keys.len());
}

const EDITS: [(&str, &str); 3] = [
    (" textureStore(finishOut,p,vec4f(.5+.5*n,m.x));", " var lavaFoot=vec2f(0.);
 if(!actors){
  if(pages[slot].info.w==-87.){
   let look=lvLook(p,slot,pos,v,z,light.x,bounce.rgb*(.55+.45*bounce.w),cam.now.w);
   textureStore(finishOut,p,vec4f(.5+.5*look.n,look.rough));textureStore(radiance,p,vec4f(look.light,look.mirror));return;
  }
  lavaFoot=lvFoot(pos);let char=mix(vec3f(1.),vec3f(.20,.15,.14),lavaFoot.x);base*=char;material*=char;
 }
 textureStore(finishOut,p,vec4f(.5+.5*n,m.x));"),
    ("var mirrorGain=select(0.,weight,m.w>.12&&kind!=7u);", "color+=max(base,vec3f(.02))*lvBank(pos,n)+vec3f(.80,.10,.008)*LV_GLOW*lavaFoot.y*.7;var mirrorGain=select(0.,weight,m.w>.12&&kind!=7u);"),
    ("  let f0=mix(vec3f(.039),max(a.ink,vec3f(.041)),f.y);", "  result+=max(a.ink,vec3f(.02))*lvBank(pos,n);
  let f0=mix(vec3f(.039),max(a.ink,vec3f(.041)),f.y);"),
];

/// Every lighting program of such a map, after all other edits.
pub(crate) fn surface(s: &mut String, map: Option<u8>) {
    let Some((_, _, places)) = of(map) else { return };
    if !s.contains("fn shade(") || s.contains("fn e28row(") { return }
    if let Some((old, _)) = EDITS.iter().find(|(old, _)| s.matches(old).count() != 1) {
        eprintln!("lava as ground: this program has no place for {old}");
        return;
    }
    for (old, new) in EDITS { *s = s.replacen(old, new, 1); }
    let bank = super::programs::geology::tuned("lava_bank", 1.);
    let glow = super::programs::geology::tuned("lava_glow", 1.);
    s.push_str(&format!("\nconst LV_BANK:f32={bank:?};\nconst LV_GLOW:f32={glow:?};\n"));
    s.push_str(places);
    s.push_str(include_str!("../lava_page.wgsl"));
}
