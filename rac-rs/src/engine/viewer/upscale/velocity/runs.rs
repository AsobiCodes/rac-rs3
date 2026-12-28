//! The object motion pass uses one pipeline regardless of texture, material
//! or winding. Keep the same index order. A fully posed slot never reads
//! its static bind position in either of the vertex shader's pose paths.
use super::{Draw, Objects};
use crate::viewer::Scene;

#[derive(Default)]
pub(super) struct Runs {
    pub(super) posed:Vec<bool>,
    pub(super) valid:usize,
}

pub(super) fn enabled()->bool {
    crate::devtune::f32("motion_runs",0.)>0.5 && std::env::var_os("RAC_WGSL_DIR").is_none()
}

impl Objects<'_> {
    pub(super) fn plan(&mut self, scene:&Scene) {
        let Some(p)=&mut self.props else {return;};
        let count=scene.props_inst.len();
        if count==0 || count!=scene.slot_runs.len() || count!=scene.props_ranges.len() {return;}
        const BYTES:u64=std::mem::size_of::<crate::viewer::gpuskin::PoseEntry>() as u64;
        let mut high=0u64;
        for inst in &scene.props_inst {
            if inst.k[3]!=0 { high=high.max((u64::from(inst.k[2])+u64::from(inst.k[3]))*BYTES); }
        }
        // The shader addresses posed locations as three words of six per vertex.
        if high>p.5.size() || high>u32::MAX as u64 || (count as u64)*std::mem::size_of::<crate::viewer::gpuskin::PropInst>() as u64 > p.4.size() {return;}
        self.runs.valid=count;
        let mut proved=scene.props_live_draws(|s| {
            let n=scene.props_ranges[s].len();
            n!=0 && n<=scene.props_inst[s].k[3] as usize
                && scene.clip_masked.iter().all(|&(i,_)|i as usize!=s)
        });
        proved.sort_unstable_by_key(|d|d.start);
        let mut draws:Vec<Draw>=Vec::with_capacity(p.3.len());
        let flags=&mut self.runs.posed;
        let (mut steps,mut plain)=(0u64,0u64);
        for d in &p.3 {
            let full=proved.binary_search_by_key(&d.start,|f|f.start).is_ok_and(|j|proved[j].count==d.count);
            if full {steps+=d.count as u64;} else {plain+=d.count as u64;}
            if let Some(prev)=draws.last_mut()
                && flags.last()==Some(&full) && prev.count%3==0 && prev.start.checked_add(prev.count)==Some(d.start)
                && let Some(n)=prev.count.checked_add(d.count)
            {
                prev.count=n;
            } else {
                draws.push(Draw{..*d});
                flags.push(full);
            }
        }
        if crate::devtune::f32("winner_report",0.)>0.5 {
            eprintln!("motion ranges: {} to {} draws, posed={} mixed={} copy={} of {}",
                p.3.len(),draws.len(),steps/3,plain/3,high,p.5.size());
        }
        p.3=draws;
    }
}
