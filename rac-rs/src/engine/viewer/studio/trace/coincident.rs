//! Remove exact zero edges from the ray builder's current posed index
//! suffix. Leave the raster mesh, room primitive IDs, vertices, bounds
//! and admitted source budgets unchanged. No bind-pose assumptions.
use super::Trace;

const PROBES:usize=64;

#[inline]
fn collapsed(pos:&[[u32;3]], face:[u32;3])->bool {
    let a=pos[face[0] as usize];
    let b=pos[face[1] as usize];
    let c=pos[face[2] as usize];
    a==b || b==c || c==a
}

impl Trace {
    pub(super) fn compact_pose(&mut self,first:usize){
        let n=self.tri.len()-first;
        if n<16_384 || !self.skip_collapsed{return;}
        // Positions and indices were validated in append. Bit equivalence
        // is intentional, including the sign of zero. Probes only select
        // whether to do extra CPU work. No sample ever hides another face.
        let pos=bytemuck::cast_slice::<[f32;3],[u32;3]>(&self.pos);
        let faces=&mut self.tri[first..];
        let count=(0..PROBES).filter(|&i|collapsed(pos,faces[(2*i+1)*n/(2*PROBES)])).count();
        if count<PROBES/2{return;}
        let _span=crate::viewer::profile::span("pose_compact");
        let mut keep=0usize;
        for i in 0..n {
            let face=faces[i];
            faces[keep]=face;
            keep+=usize::from(!collapsed(pos,face));
        }
        // Keep downstream spans stable over small changes in the count.
        // Never repeat a real triangle. Preserve even a fully dormant slot.
        let len=keep.max(1).next_multiple_of(256).min(n);
        let corner=faces[0][0];
        faces[keep..len].fill([corner;3]);
        self.tri.truncate(first+len);
        self.omitted+=n-len;
        if !self.compact_logged && len<n {
            self.compact_logged=true;
            eprintln!("studio: posed ray geometry {n} to {len} triangles, {keep} active");
        }
    }
}
