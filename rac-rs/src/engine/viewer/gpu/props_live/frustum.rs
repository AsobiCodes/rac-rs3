//! Cull only the two display lists. A hidden slot still casts shadows and
//! participates in reflections and simulation. The vertex shader changes
//! clip Z, so the four side planes alone are eligible here.
use super::{Scene, live_kind};
use crate::viewer::{gpu::pose_lean::Lean, gpuskin};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

fn planes(vp: &[[f32;4];4]) -> [[f32;5];4] {
    std::array::from_fn(|i| {
        let v = vp.map(|p| if i&1 == 0 { p[3]+p[i/2] } else { p[3]-p[i/2] });
        let length = (v[0]*v[0]+v[1]*v[1]+v[2]*v[2]).sqrt();
        [v[0],v[1],v[2],v[3],length]
    })
}

fn outside(p: &[[f32;5];4], [x,y,z]:[f32;3], r:f32) -> bool {
    if !r.is_finite() || r<0. || ![x,y,z].iter().all(|v| v.is_finite()) {return false;}
    // Expand the radius and allow for rounding both pose and projection.
    // The absolute margin is much larger than the clipper's epsilon.
    p.iter().any(|&[a,b,c,d,len]| {
        let margin=0.25+0.0001*((a*x).abs()+(b*y).abs()+(c*z).abs()+d.abs());
        a*x+b*y+c*z+d < -(r*1.005+0.1)*len-margin
    })
}

pub(in crate::viewer::gpu) fn visible(scene:&Scene, vp:&[[f32;4];4], lean:&Lean) -> Vec<bool> {
    let cull=crate::devtune::f32("prop_frustum",0.)>0.5;
    let report=report_due();
    let n=scene.props_inst.len();
    if (!cull && !report) || scene.props_sj.is_none() || scene.slot_runs.len()!=n ||
        scene.sun_rad.len()!=n || !scene.props_shown || !super::enabled() {return Vec::new();}
    let side=planes(vp);
    let mut keep=vec![true; n];
    for (s,i) in scene.props_inst.iter().enumerate() {
        if !live_kind(i.k[0]) {continue;}
        // The lean pose's CPU shell is sampled, not an enclosure. An alias
        // sharing such a GPU pose is equally ineligible for this test.
        let partial=i.k[3]!=0 && lean.has_base(i.k[2]);
        if !partial && let Some((c,r))=gpuskin::slot_sphere(i,scene.sun_rad[s]) {
            keep[s]=!cull || !outside(&side,c,r);
        }
        if report {
            let triangles=scene.slot_runs[s].iter().map(|r|r.2/3).sum::<u32>();
            if triangles>=2000 {
                let mut bins=[0u32;4];
                for &(di,_,count) in &scene.slot_runs[s] {
                    let Some(d)=scene.props.draws.get(di as usize) else {continue};
                    let (lo,hi)=scene.tie_alpha.bound(d.texture);
                    let k=if lo==255 {0}else if hi<=186 {1}else if hi<=250 {2}else{3};
                    bins[k]+=count/3;
                }
                eprintln!("prop view: slot={s} keep={} lean={partial} tint={} a={:.6} b={:.6} shift={:.3} faces={triangles} bins={bins:?}",
                    keep[s],i.k[1],i.a[1],i.tint[3],i.a[3]);
            }
        }
    }
    keep
}

fn report_due() -> bool {
    static LAST:AtomicU64=AtomicU64::new(0);
    if crate::devtune::f32("prop_ledger",0.)<0.5 {return false;}
    let now=super::report_stamp();
    if now.saturating_sub(LAST.load(Relaxed))<1_000_000_000 {return false;}
    LAST.store(now,Relaxed);
    true
}
