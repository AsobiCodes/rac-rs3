//! Queue-only index bank moves. The list owns the command buffer and the
//! original queue, and submits between the same two ranges of writes.
//! No window image, capture hook or cancellable texture can be referenced.
use super::{Op, Pending, lock};
use std::panic::Location;
use wgpu::{Buffer, CommandBuffer, Queue, Texture};

pub(super) struct Move {
    queue: Queue,
    commands: CommandBuffer,
}

impl Move {
    pub(super) fn submit(self) {
        let _span = crate::viewer::profile::span("ap_list_submit");
        self.queue.submit(Some(self.commands));
    }
}

impl Pending<Buffer, Texture> {
    #[track_caller]
    pub(in crate::viewer) fn move_indices(&self, queue: &Queue, commands: CommandBuffer) {
        let job = Box::new(Move { queue: queue.clone(), commands });
        let mut list = lock(&self.cur);
        // Keep the skipped-frame settlement bound even for a copy with
        // no fresh indices. Count retained command resources conservatively.
        list.own_bytes += 256 << 10;
        list.ops.push(Op::MoveIndices { job, site: Location::caller() });
    }
}
