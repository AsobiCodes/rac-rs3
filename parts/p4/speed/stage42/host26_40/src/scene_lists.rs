//! CPU inventory of the loaded packet. No graphics readback, waits or
//! timestamps. Approximate frustum populations only, before live edits,
//! transient occluders and hysteresis. Never feeds into the actual draws.
use super::{Camera,Data};
pub(super) struct Inventory {
    items:Vec<[f32;24]>, batches:Vec<[u32;4]>, next:u32,
}
impl Inventory {
    pub(super) fn new(data:&Data)->Option<Self> {
        if super::programs::geology::tuned("scene_lists",0.)<=0.5 ||
            std::env::var("RAC_TEST_WINDOW").as_deref()!=Ok("hidden") {return None;}
        let items:Vec<[f32;24]>=bytemuck::cast_slice(&data["instances"]).to_vec();
        let batches:Vec<[u32;4]>=bytemuck::cast_slice(&data["batches"]).to_vec();
        let shrinking=items.iter().filter(|x|x[19]<0.).count();
        eprintln!("packet lists: {} instances, {} batches, {shrinking} shrinking",items.len(),batches.len());
        Some(Self {items,batches,next:0})
    }

    pub(super) fn sample(&mut self,c:Camera,detail:f32,width:u32) {
        self.next=self.next.wrapping_add(1);
        if self.next%83!=1 {return;}
        let mut totals=[0u64;10];
        let mut by_form=std::collections::BTreeMap::<usize,(u64,u64,u64)>::new();
        let mut by_d=vec![0u64;6];
        let last=self.batches.last().copied().unwrap_or_default();
        let pace=f32::from_bits(last[0]);
        let pace=if (0.05..=8.).contains(&pace) {pace} else {1.};
        let reach=(3845.12*c.tan_half[0]/width.max(1) as f32).min(1.);
        for it in &self.items {
            if it[19]==0.0009765625 || it[23]<0. {continue;}
            let delta:[f32;3]=std::array::from_fn(|i|it[12+i]-c.eye[i]);
            let axis=|v:[f32;3]|->(f32,f32){
                let z=(0..3).map(|i|v[i]*delta[i]).sum();
                let h=(0..3).map(|i|v[i].abs()*it[16+i]).sum();
                (z,h)
            };
            let (z,h)=axis(c.forward);
            let near=z-h;
            if z+h<0.03 {continue;}
            let outside=|v,x| {let (d,r)=axis(v); d.abs()>r+(z+h)*x+0.01};
            if outside(c.right,c.tan_half[0]) || outside(c.up,c.tan_half[1]) {continue;}
            let first=it[15] as usize;
            let n=it[22] as usize;
            if n==0 || n>6 || first>=self.batches.len(){continue;}
            let distance=(0..3).map(|i|(delta[i].abs()-it[16+i]).max(0.).powi(2)).sum::<f32>().sqrt();
            let at=if last[1]==1 {near} else {distance}*pace;
            let large=it[19]==300. && it[16].max(it[17]).max(it[18])>=it[21]&&self.batches[first][2]>0;
            let k=if large || n==1 {0} else if at>=it[21] {n-1}
                else if n>2 && at>=it[20] {n-2}
                else if n==2 && at>=it[20] {1}
                else if n<4 {0} else {
                    let scale=(0..3).map(|i|it[i]*it[i]+it[i+4]*it[i+4]+it[i+8]*it[i+8])
                        .fold(0.,f32::max).sqrt();
                    (1..=n-3).rev().find(|&j|self.batches.get(first+n+j-1)
                        .is_some_and(|b|at>=scale*f32::from_bits(b[0]))).unwrap_or(0)
                };
            let Some(b)=self.batches.get(first+k) else{continue};
            let count=(u64::from(b[1])+u64::from(b[2]))/3;
            totals[0]+=1;
            totals[1]+=count;
            totals[2]+=u64::from(b[2])/3;
            if it[19]<0. && near*reach> -it[19]+0.25 {totals[3]+=count;}
            if b[1]>0 && b[2]>0 {totals[4]+=count;}
            totals[5+k.min(4)]+=count;
            let f=by_form.entry(first+k).or_default();
            f.0+=count;f.1+=1;f.2=u64::from(b[1])/3;
            by_d[[5.,10.,20.,40.,80.].partition_point(|&d|d<distance)]+=count;
        }
        let mut major:Vec<_>=by_form.into_iter().collect();
        major.sort_unstable_by_key(|r|std::cmp::Reverse(r.1.0));
        major.truncate(6);
        eprintln!("packet sample: {totals:?} distances {by_d:?} top {major:?} detail {detail:.2}");
    }
}
