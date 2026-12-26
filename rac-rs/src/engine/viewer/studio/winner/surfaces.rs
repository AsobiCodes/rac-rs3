//! RAC_TUNE surface_log=1: find-out. One line per page of the scenery that is drawn: which picture of the disc, which material row of the room
//! (relief, grain), and how much of the picture is finer than the disc's own 128 points, for the question "is this pattern in the picture
//! or in the material laid over it".
use super::backend::Data;
use std::collections::HashMap;
const SIDE:[usize;3]=[128,512,1280];

fn f(b:&[u8],i:usize)->f32 {b.get(4*i..4*i+4).map_or(0.,|v|f32::from_le_bytes(v.try_into().unwrap()))}
fn u(b:&[u8],i:usize)->u32 {b.get(4*i..4*i+4).map_or(0,|v|u32::from_le_bytes(v.try_into().unwrap()))}

/// Mean colour, share of the light that changes within one point of a 128 picture, share of the picture where it changes by more than 6 %.
fn fine(rgba:&[u8],side:usize)->([f32;3],f32,f32) {
    let cell=side/128;
    let mut mean=[0f32;3];
    let (mut sum,mut busy,mut all)=(0f64,0usize,0usize);
    for y in 0..128 {for x in 0..128 {
        let mut c=[0f32;3];
        let mut l=Vec::with_capacity(cell*cell);
        for j in 0..cell {for i in 0..cell {
            let p=&rgba[4*((y*cell+j)*side+x*cell+i)..];
            let q=[0,1,2].map(|k|f32::from(p[k]));
            for k in 0..3 {c[k]+=q[k];}
            l.push(0.3*q[0]+0.6*q[1]+0.1*q[2]);
        }}
        let m=l.iter().sum::<f32>()/l.len() as f32;
        for v in &l {let d=(v-m)/m.max(8.);sum+=f64::from(d*d);busy+=usize::from(d.abs()>0.06);}
        all+=l.len();
        for k in 0..3 {mean[k]+=c[k]/(cell*cell) as f32/16384.;}
    }}
    (mean,(sum/all as f64).sqrt() as f32,busy as f32/all as f32)
}
/// Square metres of every page as it stands in the level.
fn areas(g:&Data)->HashMap<usize,(f32,usize)> {
    let mut out:HashMap<usize,(f32,usize)>=HashMap::new();
    let (v,ix,b)=(&g["vertices"],&g["indices"],&g["batches"]);
    for m in g["instances"].chunks_exact(96) {
        if f(m,23)<0. {continue;}
        let k=4*f(m,15) as usize;
        let (start,n)=(u(b,k) as usize,(u(b,k+1)+u(b,k+2)) as usize);
        let at=|i:usize|->[f32;3] {let p=8*u(ix,start+i) as usize;std::array::from_fn(|r|(0..3).map(|c|f(m,4*r+c)*f(v,p+c)).sum::<f32>())};
        for t in (0..n).step_by(3) {
            let [a,b,c]=[at(t),at(t+1),at(t+2)];
            let (e,h):([f32;3],[f32;3])=(std::array::from_fn(|i|b[i]-a[i]),std::array::from_fn(|i|c[i]-a[i]));
            let n=[e[1]*h[2]-e[2]*h[1],e[2]*h[0]-e[0]*h[2],e[0]*h[1]-e[1]*h[0]];
            let s=out.entry(f(v,8*u(ix,start+t) as usize+3) as usize).or_default();
            s.0+=0.5*n.iter().map(|x|x*x).sum::<f32>().sqrt();
            s.1+=1;
        }
    }
    out
}
/// Per page of a body that stands in for one of the disc's: which pictures the disc's body wears (their keys, or the page number).
fn before(g:&Data,keys:&[&str])->HashMap<usize,std::collections::BTreeSet<String>> {
    let mut out:HashMap<usize,std::collections::BTreeSet<String>>=HashMap::new();
    let Some(swaps)=g.get("source_replacements") else {return out;};
    let (v,ix,b,rows)=(&g["vertices"],&g["indices"],&g["batches"],&g["instances"]);
    let mut seen:HashMap<usize,std::collections::BTreeSet<usize>>=HashMap::new();
    let mut pages=|row:usize|->std::collections::BTreeSet<usize> {
        let k=4*f(rows,24*row+15) as usize;
        seen.entry(k).or_insert_with(|| {
            let (start,n)=(u(b,k) as usize,(u(b,k+1)+u(b,k+2)) as usize);
            (0..n).step_by(3).map(|t|f(v,8*u(ix,start+t) as usize+3) as usize).collect()
        }).clone()
    };
    for w in swaps.chunks_exact(8) {
        let (old,new)=(pages(u(w,0) as usize),pages(u(w,1) as usize));
        for p in new {out.entry(p).or_default().extend(old.iter().map(|&q|keys.get(q).map_or_else(||format!("p{q}"),|k|(*k).to_owned())));}
    }
    out
}
pub(super) fn log(level:usize,room:&Data,g:&Data) {
    if crate::devtune::f32("surface_log",0.)<0.5 {return;}
    let keys:Vec<&str>=g.get("catalog.tsv").and_then(|t|std::str::from_utf8(t).ok()).unwrap_or("").lines().filter_map(|l|l.split_whitespace().next()).collect();
    let (Some(lights),Some(atlas))=(room.get("lights.bin"),room.get("surfaces.bin")) else {return;};
    let area=areas(g);
    let old=before(g,&keys);
    let mut list:Vec<_>=area.into_iter().collect();
    list.sort_by(|a,b|b.1.0.total_cmp(&a.1.0));
    let vec=|i:usize|->[f32;4] {std::array::from_fn(|k|f(lights,4*i+k))};
    let mut grains:HashMap<usize,f32>=HashMap::new();
    for (page,(m2,faces)) in list {
        let p=&g["pages"][32*page..32*page+32];
        let (bank,layer)=(f(p,0) as usize,f(p,1) as usize);
        let side=SIDE[bank.min(2)];
        let size:usize=(0..8).map(|i|4*(side>>i).pow(2)).sum();
        let (mean,rough,busy)=g[&format!("bank{bank}")].get(layer*size..layer*size+4*side*side).map_or_else(Default::default,|b|fine(b,side));
        let row=f(p,7) as usize;
        let [basis,opt,resp,tile]=[0,1,2,3].map(|k|vec(1040+5*(row&65535)+k));
        if row>0 {*grains.entry(basis[0] as usize).or_default()+=m2;}
        eprintln!("SURFACE map {level} page {page} key {} {m2:.0} m2 {faces} faces | {side} layer {layer} mean {mean:.0?} fine {rough:.3} busy {busy:.2} | kind {} mark {} gain {:.2?} row {row} basis {basis:.3?} opt {opt:.4?} resp {resp:.3?} tile {tile:.3?} | instead of {}",
            keys.get(page).copied().unwrap_or("-"),f(p,2),f(p,3),[f(p,4),f(p,5),f(p,6)],old.get(&page).map_or_else(||"-".into(),|s|s.iter().take(24).cloned().collect::<Vec<_>>().join(" ")));
    }
    // What the grain pictures are: how uneven, and in how large grains (contrast at 512, 128 and 32 points).
    let (n,side)=(u(atlas,2) as usize,512usize);
    for (layer,m2) in grains {
        let mut start=16;
        let mut say=String::new();
        for mip in 0..5 {
            let w=side>>mip;
            if let Some(b)=atlas.get(start+4*w*w*layer..start+4*w*w*(layer+1)) {
                let mid:[f32;4]=std::array::from_fn(|k|b.chunks_exact(4).map(|p|f32::from(p[k])).sum::<f32>()/(w*w) as f32);
                let dev:[f32;4]=std::array::from_fn(|k|(b.chunks_exact(4).map(|p|(f32::from(p[k])-mid[k]).powi(2)).sum::<f32>()/(w*w) as f32).sqrt());
                say+=&format!(" {w}: {dev:.1?}");
                if mip==0 {say+=&format!(" mean {mid:.0?}");}
            }
            start+=4*w*w*n;
        }
        eprintln!("SURFACE map {level} grain layer {layer} of {n}, on {m2:.0} m2:{say}");
    }
}
