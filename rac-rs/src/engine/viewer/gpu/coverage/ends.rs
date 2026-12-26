//! [PC] Where a piece of scenery with an end of its own (plants, moss, small fixtures) leaves the picture: by its size there, never at one
//! fixed distance for small and large alike. RAC_TUNE view_cull=1 (off: the packet's own ends, in one step).
//!
//! The end moves out to where the piece is `view_cull_px` pixels large on the reference picture (visibility.wgsl `reach` follows the real
//! height and a zoom), never nearer than the packet has it, and the piece shrinks to nothing over the last part of the way. A map whose
//! pieces would add more than `view_cull_tris` triangles to a picture gets a larger limit, found here from its own tables.
//! A row with the new rule carries its end as a negative number (`Item.h.w`); 300 still means: never.
use super::error::FOCAL;

/// Limits tried, in pixels, the finest first.
const STEPS:[f32;8]=[2.,2.5,3.,4.,5.,6.5,8.5,12.];
/// No piece is drawn past this (the far plane of Draw distance High).
const LAST:f32=2000.;
/// Share of the full circle that a picture shows (about 67 degrees; what hides behind something is not taken off).
const SHARE:f32=0.19;
/// A piece keeps its full size up to the end that the packet gives it: the shrinking (the last fifth, visibility.wgsl) lies behind that.
const FULL:f32=1.25;
/// Places in the map the count is made for.
const EYES:usize=64;

/// Largest side of the piece's box in the world.
fn size(m:&[f32;24])->f32 {2.*m[16].max(m[17]).max(m[18])}
fn ends(m:&[f32;24])->bool {m[23]>=0. && m[19]!=300. && m[19]>0. && size(m).is_finite()}
/// Triangles of the form that stands at depth `d`.
fn weight(m:&[f32;24],batches:&[[u32;4]],d:f32)->f32 {
    let n=(m[22] as usize).max(1);
    let form=if n>1 {usize::from(d>=m[20])+usize::from(n>2 && d>=m[21])} else {0};
    batches.get(m[15] as usize+form).map_or(0.,|b|(b[1]+b[2]) as f32/3.)
}

/// The pixel limit for this map and the triangles that it adds to a picture (nine of ten places have fewer).
fn limit(rows:&[[f32;24]],batches:&[[u32;4]],least:f32,room:f32)->(f32,f32,f32) {
    let list:Vec<&[f32;24]>=rows.iter().filter(|m|ends(m)).collect();
    if list.is_empty() {return (least,0.,0.);}
    let mut more:Vec<[f32;STEPS.len()]>=(0..EYES.min(list.len())).map(|k|{
        let eye=list[k*list.len()/EYES.min(list.len())];
        let mut sum=[0f32;STEPS.len()];
        for m in &list {
            let d=(0..3).map(|j|(m[12+j]-eye[12+j]).powi(2)).sum::<f32>().sqrt();
            if d<=m[19] || d>LAST {continue;}
            let px=size(m)*FOCAL/d;
            if px<STEPS[0] {continue;}
            let w=weight(m,batches,d)*SHARE;
            for (s,step) in sum.iter_mut().zip(STEPS) {if px>=step {*s+=w;}}
        }
        sum
    }).collect();
    let mut at=|i:usize| {
        more.sort_unstable_by(|a,b|a[i].total_cmp(&b[i]));
        more[(more.len()*9/10).min(more.len()-1)][i]
    };
    let finest=at(0);
    for (i,step) in STEPS.into_iter().enumerate() {
        let n=at(i);
        if step>=least && (n<=room || i+1==STEPS.len()) {return (step,n,finest);}
    }
    (least,finest,finest)
}

/// Gives every piece of `items` with an end of its own the new one; `rows` is the packet's own copy of them.
pub(super) fn by_size(items:&mut [u8],rows:&mut [[f32;24]],batches:&[u8]) {
    if crate::devtune::f32("view_cull",0.)<0.5 {return;}
    let began=std::time::Instant::now();
    let batches:Vec<[u32;4]>=batches.chunks_exact(16).map(bytemuck::pod_read_unaligned).collect();
    let now:Vec<[f32;24]>=items.chunks_exact(96).map(bytemuck::pod_read_unaligned).collect();
    let least=crate::devtune::f32("view_cull_px",STEPS[0]).max(0.5);
    let (px,added,finest)=limit(&now,&batches,least,crate::devtune::f32("view_cull_tris",500_000.));
    let (mut count,mut moved)=(0usize,0usize);
    for (id,(bytes,mut m)) in items.chunks_exact_mut(96).zip(now).enumerate() {
        if !ends(&m) {continue;}
        let end=(size(&m)*FOCAL/px).min(LAST).max(m[19]*FULL);
        count+=1;
        moved+=usize::from(end>m[19]*FULL);
        m[19]=-end;
        bytes[76..80].copy_from_slice(&m[19].to_le_bytes());
        if let Some(row)=rows.get_mut(id) {row[19]=m[19];}
    }
    eprintln!("view_cull: {count} pieces with an end of their own, {moved} go further now, until they are {px} px small; at most about {:.0} thousand triangles more in a picture (at {} px: {:.0}), {} ms",
        added/1000.,STEPS[0],finest/1000.,began.elapsed().as_millis());
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(x:f32,half:f32,end:f32)->[f32;24] {
        let mut m=[0f32;24];
        m[12]=x;(m[16],m[17],m[18],m[19])=(half,half,half,end);
        (m[20],m[21],m[22])=(10.,50.,3.);
        m
    }
    #[test]
    fn a_map_with_too_many_gets_a_larger_limit() {
        let batches=[[0,3000,0,0],[0,900,0,0],[0,300,0,0]];
        let few:Vec<_>=(0..50).map(|i|row(i as f32*10.,1.,100.)).collect();
        assert_eq!(limit(&few,&batches,2.,500_000.).0,2.);
        let many:Vec<_>=(0..200_000).map(|i|row((i%2000) as f32,0.5,60.)).collect();
        assert!(limit(&many,&batches,2.,500_000.).0>2.);
        assert_eq!(weight(&few[0],&batches,20.),300.);
        assert_eq!(weight(&few[0],&batches,60.),100.);
    }
}
