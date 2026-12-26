//! RAC_STEP_LOG="x,y,z,r": which way and which distance step draws the scenery within r metres of a place, again whenever that changes.
use super::LayerSet;
use crate::viewer::gpu::coverage::Packet;
use std::sync::{Mutex,OnceLock};
impl LayerSet {
    pub(in crate::viewer) fn steps(&self,p:&Packet,eye:[f32;3],f:[f32;3]) {
        static AT:OnceLock<Option<[f32;4]>>=OnceLock::new();
        static LAST:Mutex<String>=Mutex::new(String::new());
        let Some([x,y,z,r])=*AT.get_or_init(||{
            let v:Vec<f32>=std::env::var("RAC_STEP_LOG").ok()?.split(',').filter_map(|s|s.trim().parse().ok()).collect();
            v.try_into().ok()
        }) else {return};
        let away=|c:[f32;3]|super::norm([c[0]-x,c[1]-y,c[2]-z]);
        let mut text=String::new();
        for (i,b) in self.layers.iter().enumerate() {
            for run in &b.runs {
                let part=&b.parts[run.mesh];
                for k in run.start as usize..run.end as usize {
                    let (c,e)=b.boxes[k];
                    if away(c)>r {continue;}
                    let step=if part.adaptive.is_some() {b.calibration.level(k)} else {part.band(eye,(c,e))};
                    let route=p.routes.get(i).and_then(|v|v.get(k)).copied().unwrap_or("-");
                    text+=&format!("  live {} step {step} way {route:?} middle {c:.1?} half {e:.1?} steps at {:?} measured {} middle form {} far form {} group {:?} end {}\n",
                        b.inventory.asset,part.bands,part.adaptive.is_some(),!part.light.is_empty(),!part.far.is_empty(),run.tier.map(|t|(t.0,t.1)),run.distance);
                }
            }
        }
        for (id,row) in p.rows.iter().enumerate() {
            let c=[row[16],row[17],row[18]];
            let at=[row[12],row[13],row[14]];
            if away(at)>r {continue;}
            let near=(0..3).map(|j|(at[j]-eye[j])*f[j]-c[j]*f[j].abs()).sum::<f32>();
            let step=if row[22]<=1. {0} else {i32::from(near>=row[20])+i32::from(near>=row[21])};
            let layer=p.layers.iter().find_map(|(n,m)|m.values().any(|&v|v==id).then_some(n.as_str()));
            text+=&format!("  packet {id} {} step {step} of {} hidden {} replaced {} at {at:.1?} half {c:.1?} steps at {:.1} {:.1} end {:.1}\n",
                layer.unwrap_or("original"),row[22],p.hidden.contains(&(id as u32)),p.replaced.contains_key(&id),row[20],row[21],row[19]);
        }
        let mut last=LAST.lock().unwrap_or_else(|e|e.into_inner());
        if *last!=text {eprintln!("RAC_STEP_LOG eye {eye:.1?} away {:.1}\n{text}",away(eye)); *last=text;}
    }
}
/// RAC_STEP_SHARE=1: every 200 redraws, per class of the scenery in view, how many placements draw their near / middle / far form.
pub(in crate::viewer) fn share(p:&Packet,eye:[f32;3],f:[f32;3]) {
    static ON:OnceLock<bool>=OnceLock::new();
    static N:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
    if !*ON.get_or_init(||std::env::var("RAC_STEP_SHARE").is_ok_and(|v|v=="1"))
        || N.fetch_add(1,std::sync::atomic::Ordering::Relaxed)%200!=199 {return;}
    let class=crate::viewer::gpu::coverage::error::classes(p);
    let mut count:std::collections::BTreeMap<&str,[usize;3]>=Default::default();
    for (id,row) in p.rows.iter().enumerate() {
        if row[23]<0. || p.hidden.contains(&(id as u32)) {continue;}
        let d:[f32;3]=std::array::from_fn(|j|row[12+j]-eye[j]);
        let (z,half)=((0..3).map(|j|d[j]*f[j]).sum::<f32>(),(0..3).map(|j|row[16+j]*f[j].abs()).sum::<f32>());
        let near=z-half;
        if z+half<=0. || (near>row[19].abs() && row[19]!=300.) || z+half<super::norm(d)*0.75 {continue;}
        let step=if row[22]<=1. {0} else {usize::from(near>=row[20])+usize::from(near>=row[21])};
        count.entry(&class[id]).or_default()[step.min(row[22].max(1.) as usize-1)]+=1;
    }
    eprintln!("RAC_STEP_SHARE eye {eye:.0?} near / middle / far form: {count:?}");
}
