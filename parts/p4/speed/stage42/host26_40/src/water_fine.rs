//! Hooks of `water_fine.wgsl` (fine ripples, light net, foam out of pictures) in the lake and the open sea. The other waters of the
//! game take the same text (`TEXT`) through `brine_map` (viewer/waterfx/currents.rs), so all of them have one fine structure.
//! `RAC_WATER_FINE=0` (read at the start) = every water as it was. A hook that is not found leaves that program as it was.
use std::borrow::Cow;

/// FINE_MAP = the picture array, FINE_WRAP = its repeating sampler.
pub const TEXT: &str = include_str!("../water_fine.wgsl");
/// Foam at rocks and banks: the lake and the open sea (the waters of the old pass have none).
const SHORE: &str = include_str!("../shore_foam.wgsl");

pub fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("RAC_WATER_FINE").as_deref() != Ok("0"))
}

/// The bubbles of the wakes, for a text without the wakes.
fn bubbles() -> &'static str {
    let t = include_str!("../hero_water.wgsl");
    match (t.find("fn hwHash("), t.find("// Foam = bubbles")) { (Some(a), Some(b)) if a < b => &t[a..b], _ => "" }
}

fn hooks(src: Cow<'static, str>, list: &[(&str, &str)]) -> Cow<'static, str> {
    if !on() { return src; }
    let mut s = src.replace("\r\n", "\n");
    for (from, to) in list {
        if s.matches(from).count() != 1 {
            eprintln!("water: the fine structure misses its place, old water kept: {from}");
            return src;
        }
        s = s.replacen(from, to, 1);
    }
    // The pictures are there only with the full set of layers.
    s.push('\n');
    for text in [TEXT, SHORE] { s.push_str(&text.replace("FINE_MAP", "currentChart").replace("FINE_WRAP", "tideRepeat")); }
    if !s.contains("fn hwBubbles(") { s.push_str(bubbles()); }
    Cow::Owned(s)
}

pub(super) fn pool(src: Cow<'static, str>) -> Cow<'static, str> {
    hooks(src, &[
        (" let skin=baySurface(p,cam.now.w,d,1./v.clip.w,thickness);",
         " var skin=baySurface(p,cam.now.w,d,1./v.clip.w,thickness);
 let fineNear=cam.r.w/(1280.*v.clip.w);
 let fine=waterFine(p,cam.now.w,fineNear,fineNear/max(.03,abs(d.z)),normalize(d.xy+vec2f(.00001,0.)));
 skin.transmission=1.+.55*(skin.transmission-1.)+.8*(min(fine.net,3.2)-1.)*exp(-thickness*.35);
 skin.lace*=.12+2.3*fine.lace;"),
        ("absorb*(1.+film.b)+", "absorb*(1.+.3*film.b)+"),
        ("+.043*film.a);", "+.043*film.a*(.15+2.*fine.lace));"),
        ("let n=normalize(vec3f(-skin.slope-film.xy-touch.xy,1.))*side;", "let n=normalize(vec3f(-skin.slope-film.xy-touch.xy-fine.slope,1.))*side;"),
        ("+sun+.06*edge*edge+", "+sun+.24*shoreFoam(p,cam.now.w,bankDistance(v.w,thickness,fineNear/max(.03,abs(d.z))),.3,fineNear,fineNear/max(.03,abs(d.z)),normalize(d.xy+vec2f(.00001,0.)))+"),
        ("min(2.,log2(1.+hit.t*.3))", "min(1.6,log2(1.+hit.t*.1))"),
    ])
}

pub(super) fn sea(src: Cow<'static, str>) -> Cow<'static, str> {
    // No surf round the swimmer's own body (sea.rs).
    let own = if src.contains("let own=smoothstep(1.2,2.4,") { "own*" } else { "" };
    let surf = format!("let strip={own}shoreFoam(p,time,bank,(.3+1.2*saturate(power))*(1.+.35*clamp(roll.height,-1.,1.)),fineNear,fineNear/max(.03,abs(d.z)),normalize(d.xy+vec2f(.00001,0.)));");
    // His legs stay seen through the water in deep places too.
    let body = if own.is_empty() { "0." } else { "1.-smoothstep(1.2,2.4,distance(p,hero.count.zw))" };
    let legs = format!("select(0.,exp(-column*.8)*max(bottom,{body}),up>0. && old>0.)");
    hooks(src, &[
        ("let strip=(wet*(.172+.42*lace)+fringe*(.084+.25*lace))*smoothstep(.18,.69,fan+.2*silk.z);", &surf),
        ("film.a*(.27*wet+.43*cap)", "film.a*.43*cap"),
        ("let up=select(-1.,1.,cam.eye.z>surface.z);",
         "let up=select(-1.,1.,cam.eye.z>surface.z);
    let fineNear=z*cam.r.w/(1280.*1.);
    let fine=waterFine(p,time,fineNear,fineNear/max(.03,abs(d.z)),normalize(d.xy+vec2f(.00001,0.)));"),
        ("let n=normalize(vec3f(-chop", "let n=normalize(vec3f(-fine.slope*(.55+.45*saturate(power*2.))-chop"),
        ("let atShore=column<2.;", "let atShore=bank<BANK_FAR;"),
        // The colour of the shallows runs out before the last faces of the bottom do: they stood in the deep blue as a hard polygon.
        ("let clear=exp(-column*.42);",
         "let bank=bankDistance(surface,column,fineNear/max(.03,abs(d.z)));
    let bottom=(1.-smoothstep(.6,2.4,column))*(1.-smoothstep(1.,3.3,bank));
    let clear=exp(-column*.42)*bottom;"),
        ("select(0.,exp(-column*.8),up>0. && old>0.)", &legs),
        ("let sea=mix(deep,shallow,clear)+", "let sea=mix(deep,shallow*(1.+.4*(fine.net-1.)),clear)+"),
        ("if(foot<.31){lace=seaLace(p,time,gust,foot);}",
         "if(foot<.31){lace=mix(saturate(1.25*fine.lace+.42*fine.bubble*(.35+fine.lace)),.46,smoothstep(.04,.31,foot));}"),
    ])
}
