//! A moving triangle goes through the cutout pipeline unless its entire
//! live draw has no hole flag on any material. The closed variant also
//! requires unchanged packing. Preserve depth ties by retaining index order.
pub(super) mod closed;
use super::{DrawJob, RenderPass, Renderer};
use std::ops::Range;

pub(super) fn enabled()->bool {
    crate::programs::geology::tuned("cast_solid",0.)>0.5
        && ["RAC_WGSL_DIR","RAC_E28_TAP"].iter().all(|k|std::env::var_os(k).is_none())
}

#[derive(Clone)]
pub(super) struct Pipes {
    pub cut:DrawJob,
    pub solid:Option<DrawJob>,
    pub closed:bool,
    pub mark:Option<DrawJob>,
}

impl Pipes {
    pub(super) fn draw(&self, p:&mut RenderPass<'_>, range:Range<u32>, runs:&[Range<u32>]) {
        let emit=|p:&mut RenderPass<'_>, job:&DrawJob, part:Range<u32>| {
            if part.is_empty(){return;}
            p.set_pipeline(&job.0);
            p.set_bind_group(0,&job.1,&[]);
            p.draw_indexed(part,0,0..1);
        };
        let mut start=range.start;
        if let Some(solid)=&self.solid {
            for run in runs {
                if run.start>=range.end {break;}
                if run.end<=start {continue;}
                let begin=run.start.max(start);
                let end=run.end.min(range.end);
                emit(p,&self.cut,start..begin);
                emit(p,solid,begin..end);
                start=end;
            }
        }
        emit(p,&self.cut,start..range.end);
    }
}

impl Renderer {
    pub fn solid_cast_enabled(&self)->bool { self.shared_live && (self.cast_closed || enabled()) }
    pub fn closed_cast_enabled(&self)->bool { self.shared_live && self.cast_closed }

    fn accepts_cast_page(&self, page:u32)->bool {
        if page>=2048 {return false;}
        let flags=self.params[72+page as usize].to_bits();
        if self.cast_closed {
            u64::from(page)*32 < self.pages.size() && closed::accepts(flags)
        } else {
            flags&0x0400_0000==0
        }
    }

    /// The caller has already checked vertex and index capacity, culled
    /// rejected slots, and completed the stable partition of late draws.
    pub fn cast_no_holes(&mut self, start:u32, count:u32, pages:&[u32])->bool {
        let Some(end)=start.checked_add(count) else{return false;};
        if start%3!=0 || count%3!=0 || count==0 || end>self.live_end[1] || pages.is_empty()
            || self.cast_runs.last().is_some_and(|r|r.end>start)
            || pages.iter().any(|&s|!self.accepts_cast_page(s)) {
            return false;
        }
        if let Some(last)=self.cast_runs.last_mut().filter(|r|r.end==start) {last.end=end;}
        else {self.cast_runs.push(start..end);}
        true
    }
}
