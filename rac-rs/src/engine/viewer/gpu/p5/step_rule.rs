//! The rule of coverage/error.rs for the forms of the scene layers, which the host still draws where the packet does not: a coarser form
//! waits until it is less than step_px off, and an extra plant stays until it is a few pixels small.
use super::{Draft,norm};
use crate::viewer::{fardraw::FOCAL,gpu::coverage::error};
use std::sync::atomic::{AtomicU32,Ordering::Relaxed};
/// Smaller than this many pixels: may leave the picture, or become a card.
const GONE_PX:f32=4.;
pub(super) fn on()->bool {super::super::coverage::enabled() && error::all()}
static ZOOM:AtomicU32=AtomicU32::new(0);
/// Metres per pixel against the plain view at 2560 x 1440 (`Packet::pace`), of the view that is drawn now.
pub(super) fn set_zoom(k:f32) {ZOOM.store(if k.is_finite() && on() {k.clamp(0.05,4.).to_bits()} else {0},Relaxed);}
pub(super) fn zoom()->f32 {match ZOOM.load(Relaxed) {0=>1.,b=>f32::from_bits(b)}}
impl Draft {
    pub(super) fn hold(&mut self) {
        if !on() {return;}
        let px=super::super::coverage::step_limit();
        let largest=|t:&super::Matrix|(0..3).map(|c|(0..3).map(|r|t[4*r+c]*t[4*r+c]).sum::<f32>()).fold(0.,f32::max).sqrt();
        let mut scale=vec![0f32;self.parts.len()];
        for r in &self.runs {
            for t in &self.matrices[r.start as usize..r.end as usize] {scale[r.mesh]=scale[r.mesh].max(largest(t));}
        }
        for r in &mut self.runs {
            if r.distance.is_finite() {r.distance=r.distance.max(2.*norm(self.parts[r.mesh].bounds.radius())*scale[r.mesh]*FOCAL/GONE_PX);}
        }
        let at=|i:u32|self.vertices[i as usize].pos;
        let mut n=0;
        for (p,scale) in self.parts.iter_mut().zip(scale) {
            if (p.light.is_empty() && p.far.is_empty()) || (p.bands.is_none() && p.adaptive.is_none()) {continue;}
            let far=[&p.light,&p.far].map(|f|if f.is_empty() {0.} else {
                (error::layer(&at,&self.indices,&p.spans,f).unwrap_or(f32::INFINITY)*FOCAL/px).min(1e9)});
            if let Some(b)=&mut p.bands {
                b[0]=b[0].max(far[0]*scale);
                b[1]=b[1].max(far[1]*scale).max(b[0]);
            }
            if let Some(b)=&mut p.adaptive {
                b.start[0]=b.start[0].max(far[0]);
                b.start[1]=b.start[1].max(far[1]).max(b.start[0]);
                b.card=b.card.max(b.diameter*FOCAL/GONE_PX).max(b.start[0]);
            }
            n+=1;
        }
        eprintln!("scene layer {}: {n} meshes with coarser forms, each waits for its size on the screen",self.asset);
    }
}
