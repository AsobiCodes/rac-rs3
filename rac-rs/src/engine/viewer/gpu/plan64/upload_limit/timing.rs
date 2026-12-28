//! Optional device timestamps. Only the presenter worker records these.
use crate::viewer::framecsv;
use crate::viewer::gpu::plan64::{DEVICE, HOST};
use std::time::{Duration, Instant};

fn elapsed(data: &[u8], period: f32) -> Option<Duration> {
    let a = u64::from_ne_bytes(data.get(..8)?.try_into().ok()?);
    let b = u64::from_ne_bytes(data.get(8..16)?.try_into().ok()?);
    let ns = b.checked_sub(a)? as f64 * f64::from(period);
    Duration::try_from_secs_f64(ns / 1e9).ok()
}

pub(super) fn markers(
    device: &wgpu::Device,
    q: &wgpu::Queue,
    queued: Instant,
) -> Option<(wgpu::CommandBuffer, wgpu::CommandBuffer)> {
    if !framecsv::on() || !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
        return None;
    }
    let period = q.get_timestamp_period();
    if period <= 0.0 {
        return None;
    }
    let host = HOST.reserve(16 << 10)?;
    let gpu = DEVICE.reserve(64 << 10)?;
    let label = Some("body upload");
    let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
        label,
        ty: wgpu::QueryType::Timestamp,
        count: 2,
    });
    let buffer = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label,
            size: 16,
            usage,
            mapped_at_creation: false,
        })
    };
    use wgpu::BufferUsages as U;
    let resolve = buffer(U::QUERY_RESOLVE | U::COPY_SRC);
    let read = buffer(U::COPY_DST | U::MAP_READ);
    let stamp = |begin: bool| {
        let mut enc = device.create_command_encoder(&Default::default());
        drop(enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label,
            timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                query_set: &queries,
                beginning_of_pass_write_index: begin.then_some(0),
                end_of_pass_write_index: (!begin).then_some(1),
            }),
        }));
        enc
    };
    let first = stamp(true).finish();
    let mut end = stamp(false);
    end.resolve_query_set(&queries, 0..2, &resolve, 0);
    end.copy_buffer_to_buffer(&resolve, 0, &read, 0, 16);
    let last = end.finish();
    let mapped = read.clone();
    last.map_buffer_on_submit(&read, wgpu::MapMode::Read, .., move |result| {
        let _charges = (host, gpu);
        if result.is_ok() {
            let time = mapped
                .get_mapped_range(..)
                .ok()
                .and_then(|v| elapsed(&v, period));
            mapped.unmap();
            framecsv::body(queued, 3, Duration::ZERO, 0, Duration::ZERO, time);
        }
    });
    Some((first, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_use_the_device_period_and_reject_reversed_pairs() {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(&12u64.to_ne_bytes());
        bytes[8..].copy_from_slice(&32u64.to_ne_bytes());
        assert_eq!(elapsed(&bytes, 1.5), Some(Duration::from_nanos(30)));
        assert_eq!(elapsed(&bytes[..15], 1.5), None);
        bytes[8..].copy_from_slice(&9u64.to_ne_bytes());
        assert_eq!(elapsed(&bytes, 1.5), None);
    }
}
