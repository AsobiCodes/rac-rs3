//! Skip a whole group only if none of its vertices can be indexed by the
//! current draw. For a cached but absent body the previous position is
//! still needed on return. Only an identical retained pose may be left in
//! place. The first update after a relocation always runs in full.
use super::{Crowd, backend};

#[derive(Default)]
pub(super) struct Hidden(Vec<u32>);

impl Crowd {
    pub(in crate::viewer::studio::winner) fn prior_skin(&self, r:&backend::Renderer)->Option<u32> {
        (!self.dirty && !self.private.armed && r.hidden_skin()
            && r.live_end[0]!=u32::MAX && crate::devtune::f32("body_ready",0.)<=0.5)
            .then_some(r.live_end[0])
    }

    pub(in crate::viewer::studio::winner) fn skip_hidden(&mut self, q:&wgpu::Queue,
        r:&mut backend::Renderer, prior:u32, unchanged:impl Fn(usize,usize)->bool)
    {
        let end=r.live_end[0];
        if end<=self.base_v || end==u32::MAX {return;}
        let _span=crate::viewer::profile::span("cast_hidden");
        let bits=&mut self.hidden.0;
        bits.resize(end.div_ceil(2048) as usize,0);
        bits.fill(u32::MAX);
        keep(bits,0,self.base_v);
        // Current list includes the complete ordered fade tail. The
        // acceleration structure in shared mode has a separate source.
        for (slot,e) in &self.slots {
            if e.start>=end {continue;}
            if e.end>prior || self.covered.contains(slot) || !unchanged(e.first,e.len) {
                keep(bits,e.start,e.end.min(end));
            }
        }
        let tail=end.div_ceil(64);
        let capacity=(bits.len() as u32)*2048;
        keep(bits,tail*64,capacity);
        r.set_hidden_skin(q,bits);
        if crate::devtune::f32("winner_report",0.)>0.5 {
            let hidden:u32=bits.iter().map(|w|w.count_ones()).sum();
            eprintln!("cast hidden: {hidden} of {tail} groups");
        }
    }
}

fn keep(bits:&mut [u32], first:u32, end:u32) {
    if first>=end {return;}
    let mut group=first/64;
    let limit=end.div_ceil(64);
    while group<limit {
        let offset=group%32;
        let width=(32-offset).min(limit-group);
        bits[(group/32) as usize]&=!((u32::MAX>>(32-width))<<offset);
        group+=width;
    }
}
