//! Per-cast upload state. A scene reset may reuse the same buffers.
use super::joints::Joints;
use crate::viewer::profile;

#[derive(Default)]
pub(in crate::viewer::studio::winner) struct Uploads {
    pub(super) joints: Joints,
    pub(super) sparse: bool,
    pub(in crate::viewer::studio::winner) rays: usize,
    pub(in crate::viewer::studio::winner) enabled: bool,
    pub(in crate::viewer::studio::winner) times: Times,
}

#[derive(Clone, Copy, Default)]
pub(in crate::viewer::studio::winner) struct Times(bool);

impl Uploads {
    pub(super) fn begin(&mut self) {
        self.enabled = crate::devtune::f32("cast_rows", 1.) > 0.5;
        self.sparse = self.enabled && crate::devtune::f32("cast_joint_rows", 1.) > 0.5;
        self.times = Times(crate::devtune::f32("cast_spans", 1.) > 0.5 && profile::on());
    }
}

impl Times {
    pub(in crate::viewer::studio::winner) fn active(self) -> bool {
        self.0
    }

    pub(in crate::viewer::studio::winner) fn span(
        self,
        name: &'static str,
    ) -> Option<profile::Span> {
        self.0.then(|| profile::span(name))
    }

    pub(in crate::viewer::studio::winner) fn write(
        self,
        q: &wgpu::Queue,
        b: &wgpu::Buffer,
        offset: u64,
        data: &[u8],
    ) {
        let _queue = self.span("cast_queue");
        q.write_buffer(b, offset, data);
    }
}
