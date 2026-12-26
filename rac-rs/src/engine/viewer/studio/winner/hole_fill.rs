//! Pictures with holes keep a colour under the holes (white, black, red) that nobody shall see. It shows where the eye takes a point a little
//! beside the one the hole was cut by: the shifted place of a relief, the blur of a smaller size, the wide taps at a flat angle. The result is
//! a rim round every gap (0108: hanging grass). Here the colour of the nearest solid points runs on under the holes, in every size of every
//! picture that a face with holes of the scenery wears. The holes themselves stay as they are. RAC_TUNE hole_fill=0 leaves the pictures.
use super::backend::Data;
use super::page_pics::SIDE;
use rayon::prelude::*;
const SIZES:usize=8;
/// Pictures of 1280 worked on at once: each takes about 60 MB beside itself (one a core were 1 GB for a moment). Each is spread over the cores
/// anyway: 27 of them in 0.27 s instead of 0.22 on 8 cores, 0.25 instead of 0.19 on 16 threads.
const LARGE_AT_ONCE:usize=3;

/// `rgba` = one picture with its eight sizes. False: it has no holes.
fn fill(rgba:&mut [u8],side:usize)->bool {
    let at:Vec<usize>=(0..SIZES).scan(0,|s,k|{let a=*s;*s+=4*(side>>k).pow(2);Some(a)}).collect();
    // The third size shows every hole worth a look.
    let n=side>>2;
    if rgba[at[2]..at[2]+4*n*n].chunks_exact(4).all(|p|p[3]>=250) {return false;}
    // Colour x cover, from the solid points alone, each size from the one above.
    let mut sums:Vec<Vec<[f32;4]>>=Vec::new();
    sums.push(rgba[..4*side*side].par_chunks_exact(4).map(|p| {
        let a=if p[3]>=230 {1.} else if p[3]>=92 {f32::from(p[3])/1020.} else {0.};
        [f32::from(p[0]).powi(2)*a,f32::from(p[1]).powi(2)*a,f32::from(p[2]).powi(2)*a,a]
    }).collect());
    let mut now=side;
    while now>1 && now%2==0 {
        let m=now/2;
        let up=&sums[sums.len()-1];
        let next=(0..m*m).into_par_iter().map(|i| {
            let (x,y)=(2*(i%m),2*(i/m));
            std::array::from_fn(|c|(up[y*now+x][c]+up[y*now+x+1][c]+up[(y+1)*now+x][c]+up[(y+1)*now+x+1][c])/4.)
        }).collect();
        sums.push(next);
        now=m;
    }
    if sums[0].iter().all(|p|p[3]<=0.) {return false;}
    // Down again: where a size knows little, the coarser one speaks.
    let last=sums.len()-1;
    let mut mean=[0f32;4];
    for p in &sums[last] {for c in 0..4 {mean[c]+=p[c];}}
    let mean:[f32;3]=std::array::from_fn(|c|mean[c]/mean[3].max(1e-9));
    let mut under=vec![mean;sums[last].len()];
    for k in (0..=last).rev() {
        let n=side>>k;
        let coarse=under;
        let own=&sums[k];
        under=(0..n*n).into_par_iter().map(|i| {
            let far=if k==last {coarse[i]} else {soft(&coarse,n/2,i%n,i/n)};
            let a=(own[i][3]*4.).min(1.);
            std::array::from_fn(|c|if own[i][3]>0. {own[i][c]/own[i][3]*a+far[c]*(1.-a)} else {far[c]})
        }).collect();
        if k<SIZES {
            rgba[at[k]..at[k]+4*n*n].par_chunks_exact_mut(4).zip(&under).for_each(|(p,u)| {
                // The full size keeps its solid points to the bit.
                if k==0 && p[3]>=230 {return;}
                for c in 0..3 {p[c]=(u[c].max(0.).sqrt()+0.5).min(255.) as u8;}
            });
        }
    }
    true
}
/// A point of the coarser size between its four neighbours; pictures repeat.
fn soft(a:&[[f32;3]],n:usize,x:usize,y:usize)->[f32;3] {
    let side=|v:usize|{let near=v/2;(near,if v%2==0 {(near+n-1)%n} else {(near+1)%n})};
    let ((x0,x1),(y0,y1))=(side(x),side(y));
    std::array::from_fn(|c|0.5625*a[y0*n+x0][c]+0.1875*(a[y0*n+x1][c]+a[y1*n+x0][c])+0.0625*a[y1*n+x1][c])
}
/// Bank and layer of every picture on a face that is drawn with its holes.
fn worn(g:&Data)->Option<std::collections::HashSet<(usize,usize)>> {
    let word=|b:&[u8],i:usize|b.get(4*i..4*i+4).map(|v|u32::from_le_bytes(v.try_into().unwrap()));
    let (index,vertex,pages)=(g.get("indices")?,g.get("vertices")?,g.get("pages")?);
    let mut own=std::collections::HashSet::new();
    for b in g.get("batches")?.chunks_exact(16) {
        let first=(word(b,0)?+word(b,1)?) as usize;
        for i in (first..first+word(b,2)? as usize).step_by(3) {
            own.insert(f32::from_bits(word(vertex,8*word(index,i)? as usize+3)?) as usize);
        }
    }
    Some(own.into_iter().filter_map(|p|Some((f32::from_bits(word(pages,8*p)?) as usize,f32::from_bits(word(pages,8*p+1)?) as usize))).collect())
}
pub(super) fn lay(g:&mut Data) {
    if crate::devtune::f32("hole_fill",1.)<0.5 {return;}
    let began=std::time::Instant::now();
    // Only pictures that faces with holes wear: elsewhere this channel says other things (lamps).
    let Some(cut)=worn(g) else {return;};
    let mut said=0;
    for (b,side) in SIDE.into_iter().enumerate() {
        let size:usize=(0..SIZES).map(|k|4*(side>>k).pow(2)).sum();
        let Some(bytes)=g.get_mut(&format!("bank{b}")) else {continue;};
        let mut own:Vec<&mut [u8]>=bytes.chunks_exact_mut(size).enumerate().filter(|(i,_)|cut.contains(&(b,*i))).map(|(_,p)|p).collect();
        let at_once=if side>=1280 {LARGE_AT_ONCE} else {own.len().max(1)};
        said+=own.chunks_mut(at_once).map(|some|some.par_iter_mut().filter_map(|p|fill(p,side).then_some(())).count()).sum::<usize>();
    }
    eprintln!("winner: colour under the holes of {said} pictures of {}, {:.2} s",cut.len(),began.elapsed().as_secs_f32());
}
#[cfg(test)]
mod tests {
    #[test]
    fn the_colour_runs_on_under_a_hole() {
        let side=128;
        let mut p=Vec::new();
        for k in 0..8 {let n=side>>k;for i in 0..n*n {p.extend(if i%n<n/2 {[40,90,20,255]} else {[255,255,255,0]});}}
        assert!(super::fill(&mut p,side));
        for i in 0..side*side {assert!(p[4*i].abs_diff(40)<2 && p[4*i+1].abs_diff(90)<2);}
    }
}
