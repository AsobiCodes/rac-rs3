//! Ordered water reconstructs its own surface. Keep its original light
//! masks separate so bounds for the primary opaque view never affect it.
use super::{Camera, DynamicLight, WORDS};
use crate::{alloc, programs::geology::tuned};
use wgpu::{Buffer, BufferUsages, Device, Queue};

pub(crate) struct Pool {
    frame: Buffer,
    copy: Vec<f32>,
    lights: Vec<DynamicLight>,
}

impl Pool {
    pub(crate) fn new(d:&Device, words:usize) -> Option<Self> {
        if tuned("flash_pool",0.)<=0.5 || tuned("flash_cells",0.)<=0.5 ||
            std::env::var_os("RAC_E28_TAP").is_some() {return None;}
        Some(Self {
            frame:alloc(d,words as u64*4, BufferUsages::UNIFORM | BufferUsages::COPY_DST),
            copy:vec![0.;words],lights:Vec::with_capacity(super::MAX_DYNAMIC_LIGHTS),
        })
    }

    pub(crate) fn buffer(&self)->Buffer { self.frame.clone() }
    pub(crate) fn keep(&mut self,lights:&[DynamicLight]) { self.lights.extend_from_slice(lights); }

    pub(crate) fn write(&mut self,q:&Queue,c:Camera,params:&[f32]){
        if self.lights.is_empty() {
            q.write_buffer(&self.frame,0,bytemuck::cast_slice(params));
        } else {
            self.copy.copy_from_slice(params);
            super::record(c,&mut self.lights,&mut self.copy[..WORDS],false);
            // The common count carries a separate high bit for area strips.
            self.copy[2127]=params[2127];
            q.write_buffer(&self.frame,0,bytemuck::cast_slice(&self.copy));
        }
    }
}
