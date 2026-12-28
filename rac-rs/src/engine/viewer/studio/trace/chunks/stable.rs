//! Keep the existing transform boundary and separate the mostly static
//! world-space scenery from the bodies that follow it. Large bodies have
//! their own build. Pack consecutive small meshes, with one final catch-all
//! for very dense scenes. Both staging and recording see the same ranges.
use super::{Chunks, Span, TRI_LIMIT, kept};
use super::super::IDENTITY;

pub(super) const LIMIT:usize=kept::FORMER+16;
const _:()=assert!(LIMIT<=kept::MAX);
const LARGE:usize=12*1024;
const PACK:usize=16*1024;

pub(super) fn enabled(dev:&wgpu::Device)->bool {
    crate::devtune::f32("rt_stable",0.)>0.5
        && crate::devtune::f32("studio_chunks",0.)>=3.
        && !crate::serve::on() && kept::capacity()==kept::FORMER
        && dev.limits().max_tlas_instance_count>LIMIT as u32
        && crate::devtune::f32("studio_pose_refit",0.)<0.5
        && crate::devtune::f32("r10_rebase",0.)<0.5
}

impl Chunks {
    pub(in crate::viewer::studio::trace) fn capacity(&self)->usize {
        if self.stable { LIMIT } else { kept::capacity() }
    }

    pub(in crate::viewer::studio::trace) fn scenery_done(&mut self) {
        self.scenery_groups=self.spans.len();
    }

    pub(super) fn append_world(&mut self,vertices:usize,triangles:usize) {
        let n=self.spans.len();
        let last=&mut self.spans[n-1];
        let (p,t)=(last.points.end,last.faces.end);
        if triangles==t {return;}
        let small=triangles-t<LARGE && last.faces.len()<LARGE;
        if n>=LIMIT || (n>self.scenery_groups && small && triangles-last.faces.start<=PACK) {
            last.points.end=vertices;
            last.faces.end=triangles;
        } else {
            self.spans.push(Span {points:p..vertices,faces:t..triangles,matrix:IDENTITY});
        }
    }

    // Keep the 32K fast-build threshold and existing small allocation
    // classes. Avoid rounding a large group up to twice its working size.
    pub(super) fn allocation(&self,n:usize)->usize {
        if self.stable && n>32*1024 {
            n.next_multiple_of(16*1024).min(TRI_LIMIT)
        } else {
            n.next_power_of_two().min(TRI_LIMIT)
        }
    }
}
