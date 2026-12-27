//! Per-scene live mesh storage. The caller validates and stages vertices
//! locally, so replacing a slot can safely release its two independent ranges.
//! The queue orders the writes after the preceding submitted view.
use super::{Crowd,joint_room};
use crate::viewer::GatedQueue;
use std::collections::HashSet;

pub(super) fn rebase(bind:&mut [[f32;16]],old:usize,new:usize){
    if old==new {return;}
    for v in bind {
        for j in 0..3 {
            if v[10+j]>0.000001 {v[13+j]=(v[13+j] as usize-old+new) as f32;}
        }
    }
}

fn gap(mut spans:Vec<(usize,usize)>,mut at:usize,limit:usize,n:usize)->Option<usize>{
    spans.sort_unstable();
    for (lo,hi) in spans {
        if at+n<=lo {return Some(at);}
        at=at.max(hi);
    }
    (at+n<=limit).then_some(at)
}

impl Crowd {
    fn available(&self,slot:usize,nv:usize,nj:usize)->Option<(u32,usize)>{
        let others=||self.slots.iter().filter(|(k,_)|**k!=slot).map(|(_,e)|e);
        let v=self.base_v as usize;
        let start=gap(others().map(|e|(e.start as usize,e.end as usize)).collect(),v,v+self.room,nv)?;
        let first=gap(others().map(|e|(e.first,e.first+e.len)).collect(),self.base_j,self.base_j+joint_room(),nj)?;
        Some((start as u32,first))
    }

    pub(super) fn allocate(&mut self,slot:usize,nv:usize,nj:usize,rows:&mut Vec<[f32;20]>,
        skin:&wgpu::Buffer,q:&GatedQueue)->Result<(u32,usize),&'static str>{
        if let Some(range)=self.available(slot,nv,nj){return Ok(range);}
        // Never retire geometry already accepted in this view. The previous
        // live list is a warm set, not a second reservation for this frame.
        let live:HashSet<_>=self.live.iter().copied().collect();
        let warm:HashSet<_>=self.last.iter().copied().collect();
        self.slots.retain(|k,_|live.contains(k)||warm.contains(k));
        if let Some(range)=self.available(slot,nv,nj){return Ok(range);}
        let total_v:usize=live.iter().map(|k|self.slots[k].bind.len()).sum();
        let total_j:usize=live.iter().map(|k|self.slots[k].len).sum();
        if total_v+nv>self.room {return Err("vertex capacity");}
        if total_j+nj>joint_room() {return Err("joint capacity");}
        self.slots.retain(|k,_|live.contains(k));
        if let Some(range)=self.available(slot,nv,nj){return Ok(range);}
        // A fragmented frame fits after packing. Source data is retained on
        // the CPU, and palette reads come from an immutable snapshot. Draw
        // order follows self.live, irrespective of placement in the buffer.
        let old=rows.clone();
        let mut keys:Vec<_>=live.into_iter().collect();
        keys.sort_unstable_by_key(|k|self.slots[k].start);
        let mut start=self.base_v;
        let mut first=self.base_j;
        for key in keys {
            let stamp=self.next_stamp();
            let item=self.slots.get_mut(&key).unwrap();
            let palette=&mut rows[first..first+item.len];
            palette.copy_from_slice(&old[item.first..item.first+item.len]);
            if item.start!=start || item.first!=first {
                rebase(&mut item.bind,item.first,first);
                for ix in &mut item.indices {*ix=*ix-item.start+start;}
                item.stamp=stamp;
                if item.start!=start {for row in palette {row[19]=-8192.;}}
                item.start=start;
                item.end=start+item.bind.len() as u32;
                item.first=first;
                q.write_buffer(skin,u64::from(start)*64,bytemuck::cast_slice(&item.bind));
            }
            start=item.end;
            first+=item.len;
        }
        self.dirty=true;
        Ok((start,first))
    }
}
