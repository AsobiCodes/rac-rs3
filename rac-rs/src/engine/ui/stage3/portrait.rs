//! One four-point triangle strip per strand. Keep the unchanging head data
//! resident. A posed tail and an eight-vertex strip template are the only
//! uploads during motion. The existing stage layout and depth pass apply.
use super::{Subject, QueueWrites};
use crate::portrait::Coat;
use std::sync::OnceLock;
use wgpu::{Buffer, BufferUsages, Device, RenderPass, RenderPipeline, VertexBufferLayout, VertexStepMode};
use wgpu::util::{BufferInitDescriptor, DeviceExt};

const STRAND: u64 = size_of::<[f32; 24]>() as u64;
type Strip = [[f32; 17]; 8];

pub(super) const LAYOUTS: [Option<VertexBufferLayout<'static>>; 2] =
    [Some(VertexBufferLayout {
        array_stride: STRAND,
        step_mode: VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4,4=>Float32x4,5=>Float32x4],
    }), Some(VertexBufferLayout {
        array_stride: size_of::<[f32; 17]>() as u64,
        step_mode: VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![6=>Float32x4,7=>Float32x4,8=>Float32x4,9=>Float32x4,10=>Float32],
    })];

pub(super) struct Portrait {
    pipeline: RenderPipeline,
    source: OnceLock<Option<Coat>>,
    buffers: OnceLock<(Buffer, Buffer)>,
}

impl Portrait {
    pub(super) fn new(pipeline: RenderPipeline) -> Self {
        Self { pipeline, source: OnceLock::new(), buffers: OnceLock::new() }
    }

    pub(super) fn draw(&self, d: &Device, q: &dyn QueueWrites, pass: &mut RenderPass<'_>, model: &Subject) {
        let Some(((body, matrices), placement)) = model.portrait() else { return };
        let Some(coat) = self.source.get_or_init(Coat::load) else { return };
        if !coat.matches(body.positions.len()) { return; }
        let Some(head) = matrices.get(coat.joint) else { return };
        let Some(tail) = coat.tail_rows(matrices, body.unit) else { return };
        if coat.rows.is_empty() || coat.head + tail.len() != coat.rows.len()
            || coat.rows.len() as u64 * STRAND > d.limits().max_buffer_size { return; }
        let (strands, strip) = self.buffers.get_or_init(|| {
            let usage = BufferUsages::VERTEX | BufferUsages::COPY_DST;
            let data = d.create_buffer_init(&BufferInitDescriptor {
                label: Some("portrait strands"), usage, contents: bytemuck::cast_slice(&coat.rows),
            });
            let template = super::buffer(d, size_of::<Strip>() as u64, BufferUsages::VERTEX);
            (data, template)
        });
        if !tail.is_empty() {
            q.write_buffer(strands, coat.head as u64 * STRAND, bytemuck::cast_slice(&tail));
        }
        let mut pose = [0.; 17];
        pose[..12].copy_from_slice(head);
        pose[12..16].copy_from_slice(&placement);
        pose[16] = coat.head as f32;
        q.write_buffer(strip, 0, bytemuck::cast_slice(&[pose; 8]));
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, strands.slice(..));
        pass.set_vertex_buffer(1, strip.slice(..));
        pass.draw(0..8, 0..coat.rows.len() as u32);
    }
}
