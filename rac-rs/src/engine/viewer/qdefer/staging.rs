//! A wgpu staging view queues its copy on drop. Keep it in call order until apply.
use super::{Op, Pending, lock, trace};
use std::panic::{AssertUnwindSafe, catch_unwind};

type Writes = Pending<wgpu::Buffer, wgpu::Texture>;
const LIMIT: usize = 64 << 20;
const MIN_VIEW: usize = 4 << 10;
const MAX_OPS: usize = 1024;

fn fits(listed: usize, ops: usize, bytes: usize) -> bool {
    ops < MAX_OPS && bytes >= MIN_VIEW && bytes <= LIMIT.saturating_sub(listed)
}

impl<B, T> Pending<B, T> {
    pub(in crate::viewer) fn has_backlog(&self) -> Option<bool> {
        self.cur.try_lock().ok().map(|list| !list.is_empty())
    }
}

pub(in crate::viewer) struct Staged<'a> {
    pending: &'a Writes,
    view: Option<wgpu::QueueWriteBufferView>,
    offset: u64,
    site: trace::Site,
}

impl<'a> Staged<'a> {
    // Only the drawing thread creates these views, one at a time, with the gate open.
    #[track_caller]
    pub(in crate::viewer) fn new(
        pending: &'a Writes,
        q: &wgpu::Queue,
        buffer: &wgpu::Buffer,
        offset: u64,
        bytes: usize,
    ) -> Option<Self> {
        if bytes < MIN_VIEW {
            return None;
        }
        {
            let list = pending.cur.try_lock().ok()?;
            if !fits(
                list.data.len().saturating_add(list.own_bytes),
                list.ops.len(),
                bytes,
            ) {
                return None;
            }
        }
        let size = wgpu::BufferSize::new(bytes as u64)?;
        let _event = trace::event("q_stage", "allocate", bytes);
        let view = catch_unwind(AssertUnwindSafe(|| {
            q.write_buffer_with(buffer, offset, size)
        }))
        .ok()??;
        Some(Self {
            pending,
            view: Some(view),
            offset,
            site: std::panic::Location::caller(),
        })
    }

    pub(in crate::viewer) fn slice<S: std::ops::RangeBounds<usize>>(
        &mut self,
        bounds: S,
    ) -> wgpu::WriteOnly<'_, [u8]> {
        self.view.as_mut().unwrap().slice(bounds)
    }
}

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        let Some(view) = self.view.take() else { return };
        let mut list = lock(&self.pending.cur);
        list.own_bytes += view.len();
        list.ops.push(Op::Staged {
            view,
            offset: self.offset,
            site: self.site,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_writes_and_full_lists_use_the_cpu_path() {
        assert!(!fits(0, 0, MIN_VIEW - 1));
        assert!(fits(LIMIT - MIN_VIEW, MAX_OPS - 1, MIN_VIEW));
        assert!(!fits(0, MAX_OPS, MIN_VIEW));
        assert!(!fits(LIMIT - MIN_VIEW + 1, 0, MIN_VIEW));
        assert!(!fits(usize::MAX, 0, MIN_VIEW));
    }

    #[test]
    fn probing_a_busy_list_never_waits_or_drains() {
        let p = Pending::<u32, u32>::default();
        assert_eq!(p.has_backlog(), Some(false));
        p.write_buffer(&1, 0, &[5; 4]);
        let guard = lock(&p.cur);
        assert_eq!(p.has_backlog(), None);
        drop(guard);
        assert_eq!(p.has_backlog(), Some(true));
        assert_eq!(p.take().unwrap().len(), 1);
    }

    #[test]
    #[ignore = "requires a GPU"]
    fn a_staging_view_queues_between_older_and_newer_overwrites() {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .unwrap();
        let (device, q) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let size = super::super::OWN_MIN;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let p = Writes::default();
        let mut view = Staged::new(&p, &q, &buf, 0, size).unwrap();
        view.slice(..).copy_from_slice(&vec![2; size]);
        p.write_buffer(&buf, 0, &[1; 8]);
        drop(view);
        p.write_buffer(&buf, 4, &[3; 4]);
        assert_eq!(p.listed_bytes(), size + 12);
        let mut list = p.take_frame().unwrap();
        assert_eq!(list.len(), 3);
        assert!(matches!(list.ops[1], Op::Staged { .. }));
        list.apply_mode(&q, true, "test");
        p.recycle(list);
        q.submit(std::iter::empty());
        buf.slice(..)
            .map_async(wgpu::MapMode::Read, |status| status.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = buf.slice(..).get_mapped_range().unwrap();
        assert_eq!(&bytes[..8], &[2, 2, 2, 2, 3, 3, 3, 3]);
        assert!(bytes[8..].iter().all(|&b| b == 2));
    }
}
