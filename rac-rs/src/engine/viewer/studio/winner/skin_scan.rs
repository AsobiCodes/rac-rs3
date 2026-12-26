//! `--skin-scan`: how sharp the picture lies on every body of a map, without a window or a game. A line a body: layer, mesh, piece, how often it is
//! worn, square metres of one, its box, then for every page it wears: page number, key of the disc (`-` = none), side of the page, share of the skin,
//! texels a metre along the direction in which the picture is stretched most (middle over the skin), share of the skin under 200.
use super::{backend::Data,skins};
use std::collections::{BTreeMap,HashMap};
/// Key and page of the pages made for the disc's own pieces (own.rs), pairs.
pub(super) static OWN:std::sync::Mutex<Vec<u32>>=std::sync::Mutex::new(Vec::new());

/// Texels a metre of one face in its worst direction: `p` in metres, `uv` in texels.
fn worst(p:[[f32;3];3],uv:[[f32;2];3])->f32 {
    let sub=|a:[f32;3],b:[f32;3]|[a[0]-b[0],a[1]-b[1],a[2]-b[2]];
    let dot=|a:[f32;3],b:[f32;3]|a[0]*b[0]+a[1]*b[1]+a[2]*b[2];
    let (e,f)=(sub(p[1],p[0]),sub(p[2],p[0]));
    let l=dot(e,e).sqrt().max(1e-9);
    let a=dot(e,f)/l;
    let b=(dot(f,f)-a*a).max(0.).sqrt().max(1e-9);
    let (d,h)=([uv[1][0]-uv[0][0],uv[1][1]-uv[0][1]],[uv[2][0]-uv[0][0],uv[2][1]-uv[0][1]]);
    let (x,y)=(d.map(|v|v/l),[0,1].map(|k|(h[k]-d[k]*a/l)/b));
    let (s,det)=(x[0]*x[0]+x[1]*x[1]+y[0]*y[0]+y[1]*y[1],x[0]*y[1]-x[1]*y[0]);
    (0.5*(s-(s*s-4.*det*det).max(0.).sqrt())).max(0.).sqrt()
}
pub(super) fn scan(g:&Data)->Vec<String> {
    let rows:Vec<[f32;24]>=bytemuck::pod_collect_to_vec(&g["instances"][..g["instances"].len()/96*96]);
    let swaps:Vec<[u32;2]>=g.get("source_replacements").map(|b|bytemuck::pod_collect_to_vec(&b[..b.len()/8*8])).unwrap_or_default();
    let named:HashMap<u32,u32>=swaps.iter().map(|p|(p[1],p[0])).collect();
    let gone:std::collections::HashSet<u32>=swaps.iter().map(|p|p[0]).collect();
    let labels:Vec<&str>=g.get("instances.tsv").and_then(|t|std::str::from_utf8(t).ok()).unwrap_or("").lines().skip(1).collect();
    let mut keys:HashMap<usize,String>=g.get("catalog.tsv").and_then(|t|std::str::from_utf8(t).ok()).unwrap_or("").lines().enumerate()
        .filter_map(|(i,l)|Some((i,l.split_whitespace().next()?.to_owned()))).collect();
    keys.extend(OWN.lock().unwrap_or_else(|e|e.into_inner()).chunks_exact(2).map(|p|(p[1] as usize,format!("{:x}*",p[0]))));
    let mut kinds:BTreeMap<usize,(usize,usize)>=BTreeMap::new();
    for (id,r) in rows.iter().enumerate().filter(|(id,r)|r[23]==0. && !gone.contains(&(*id as u32))) {kinds.entry(r[15] as usize).or_insert((id,0)).1+=1;}
    let mut out=Vec::new();
    for (id,worn) in kinds.into_values() {
        let from=named.get(&(id as u32)).copied().unwrap_or(id as u32) as usize;
        let label=labels.get(from).map_or("-",|l|l.split_once(char::is_whitespace).map_or("-",|x|x.1));
        let mut parts:BTreeMap<usize,Vec<(f32,f32)>>=BTreeMap::new();
        let Some(faces)=skins::faces(g,&rows[id]) else {continue;};
        for (page,p,uv,area) in faces {
            let side=g["pages"].get(32*page..32*page+4).map_or(0,|b|bytemuck::pod_read_unaligned::<f32>(b) as usize);
            let side=*super::page_pics::SIDE.get(side).unwrap_or(&128) as f32;
            parts.entry(page).or_default().push((worst(p,uv.map(|c|c.map(|v|v*side))),area));
        }
        let whole:f32=parts.values().flatten().map(|p|p.1).sum::<f32>().max(1e-9);
        let r=&rows[id];
        let mut line=format!("{}\t{worn}\t{whole:.2}\t{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",if named.contains_key(&(id as u32)) {format!("new {label}")} else {label.to_owned()},r[12],r[13],r[14],r[16],r[17],r[18]);
        for (page,mut f) in parts {
            f.sort_by(|a,b|a.0.total_cmp(&b.0));
            let all:f32=f.iter().map(|p|p.1).sum();
            let low:f32=f.iter().filter(|p|p.0<200.).map(|p|p.1).sum();
            let mut sum=0.;
            let mid=f.iter().find(|p|{sum+=p.1;sum>=0.5*all}).map_or(0.,|p|p.0);
            let side=g["pages"].get(32*page..32*page+4).map_or(0,|b|bytemuck::pod_read_unaligned::<f32>(b) as usize);
            line+=&format!("\t{page} {} {} {:.3} {mid:.0} {:.3}",keys.get(&page).map_or("-",|k|k.as_str()),super::page_pics::SIDE.get(side).unwrap_or(&0),all/whole,low/whole);
        }
        out.push(line);
    }
    out
}
#[test]
fn a_stretched_face_counts_its_worst_side() {
    let p=[[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]];
    assert!((worst(p,[[0.,0.],[300.,0.],[0.,50.]])-50.).abs()<0.1);
    assert!(worst(p,[[7.,7.];3])<1e-3);
}
