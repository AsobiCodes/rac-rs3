//! Only the presenter submits these commands.
use super::{Charge, Copies, Epoch, Stale};
use crate::viewer::gpu::plan64::why as trace;
use crate::viewer::gpu::plan64::{CHUNK_BYTES, DEVICE, HOST};

use rac_formats::level::Texture;
use std::{collections::VecDeque, sync::Arc};

struct Plane {
    dst: wgpu::Texture,
    mip: u32,
    image: Arc<Texture>,
    next: usize,
}

enum Data {
    Model(usize, usize),
    Indices(Vec<u32>, Charge),
}

struct Block {
    dst: wgpu::Buffer,
    offset: usize,
    next: usize,
    data: Data,
}

#[derive(Default)]
pub(in crate::viewer) struct Storage {
    staging: Vec<wgpu::Buffer>,
    flight: Vec<Charge>,
    planes: VecDeque<Plane>,
    blocks: VecDeque<Block>,
    charges: Vec<Charge>,
}

impl Storage {
    pub(super) fn more(&self) -> bool {
        !self.planes.is_empty() || !self.blocks.is_empty()
    }

    pub(super) fn refill(
        &mut self,
        device: &wgpu::Device,
        epoch: &Epoch,
        copies: &mut Copies,
        model: &[crate::viewer::Vertex],
    ) -> Result<(), Stale> {
        if !self.more() {
            return Ok(());
        }
        let used = if copies.complete()? {
            self.staging.clear();
            self.flight.clear();
            *copies = Copies::new();
            0
        } else if let Some(n) = copies.unsubmitted_bytes() {
            // Fill the first prefix alongside attributes and page descriptors.
            n
        } else {
            return Ok(());
        };
        let mut rec = Recorder {
            device,
            epoch,
            memory: self,
            copies,
        };
        let mut room = (2 * super::super::FRAME_BYTES).saturating_sub(used);
        while room >= CHUNK_BYTES {
            let Some(mut block) = rec.memory.blocks.pop_front() else {
                break;
            };
            let bytes: &[u8] = match &block.data {
                Data::Model(start, end) => bytemuck::cast_slice(&model[*start..*end]),
                Data::Indices(v, _memory) => bytemuck::cast_slice(v),
            };
            let end = (block.next + room).min(bytes.len());
            rec.patch(&block.dst, block.offset + block.next, &bytes[block.next..end])?;
            room -= end - block.next;
            block.next = end;
            if end < bytes.len() {
                rec.memory.blocks.push_front(block);
            }
        }
        while room >= CHUNK_BYTES {
            let Some(mut page) = rec.memory.planes.pop_front() else {
                break;
            };
            let t = page.image.as_ref();
            let row = stride(t.w).ok_or_else(|| trace::stale("record_refill"))?;
            let n = (room / row).min(t.h - page.next);
            rec.rows(&page.dst, 0, page.mip, &t.rgba, t.w, page.next, n)?;
            room -= n * row;
            page.next += n;
            if page.next < t.h {
                rec.memory.planes.push_front(page);
            }
        }
        Ok(())
    }

    pub(in crate::viewer) fn host(&mut self, bytes: usize) -> Result<(), Stale> {
        self.charges
            .push(HOST.reserve(bytes).ok_or_else(|| trace::stale("record_host"))?);
        Ok(())
    }

    pub(in crate::viewer) fn device(&mut self, bytes: usize) -> Result<(), Stale> {
        self.charges.push(
            DEVICE
                .reserve(bytes)
                .ok_or_else(|| trace::stale("record_device"))?,
        );
        Ok(())
    }
}

pub(in crate::viewer) struct Recorder<'a> {
    pub(in crate::viewer) device: &'a wgpu::Device,
    pub(in crate::viewer) memory: &'a mut Storage,
    pub(super) epoch: &'a Epoch,
    pub(super) copies: &'a mut Copies,
}

fn span(offset: usize, n: usize, capacity: u64) -> Result<(), Stale> {
    (offset % 4 == 0 && n % 4 == 0 && offset.checked_add(n).is_some_and(|end| end as u64 <= capacity))
        .then_some(())
        .ok_or_else(|| trace::stale("record_span"))
}

fn stride(width: usize) -> Option<usize> {
    width
        .checked_mul(4)?
        .checked_next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize)
        .filter(|&n| (1..=CHUNK_BYTES).contains(&n))
}

impl Recorder<'_> {
    pub(in crate::viewer) fn check(&self) -> Result<(), Stale> {
        self.epoch
            .live()
            .then_some(())
            .ok_or_else(|| trace::stale("record_check"))
    }

    fn encoder(&mut self) -> Result<wgpu::CommandEncoder, Stale> {
        self.check()?;
        self.memory
            .flight
            .push(HOST.reserve(4096).ok_or_else(|| trace::stale("record_host"))?);
        Ok(self.device.create_command_encoder(&Default::default()))
    }

    fn stage(&mut self, bytes: &[u8]) -> Result<wgpu::Buffer, Stale> {
        self.check()?;
        let n = bytes.len();
        if !(4..=CHUNK_BYTES).contains(&n) || n % 4 != 0 {
            return Err(trace::stale("record_stage"));
        }
        self.memory
            .flight
            .push(DEVICE.reserve(n).ok_or_else(|| trace::stale("record_device"))?);
        self.memory
            .flight
            .push(HOST.reserve(n).ok_or_else(|| trace::stale("record_host"))?);
        let b = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("body staging"),
            size: n as u64,
            usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        });
        b.slice(..)
            .get_mapped_range_mut()
            .map_err(|_| trace::stale("record_stage"))?
            .copy_from_slice(bytes);
        b.unmap();
        self.memory.staging.push(b.clone());
        Ok(b)
    }

    pub(super) fn buffer(&mut self, bytes: usize, usage: wgpu::BufferUsages) -> Result<wgpu::Buffer, Stale> {
        self.check()?;
        let bytes = bytes.max(4);
        self.memory.device(bytes)?;
        if bytes as u64 > self.device.limits().max_buffer_size {
            return Err(trace::stale("record_buffer"));
        }
        let b = crate::viewer::gpu::scene_ctx::sized_buffer(self.device, "private props", bytes, usage);
        (b.size() >= bytes as u64)
            .then_some(b)
            .ok_or_else(|| trace::stale("record_buffer"))
    }

    pub(super) fn relocate(
        &mut self,
        old: &wgpu::Buffer,
        from: usize,
        new: &wgpu::Buffer,
        to: usize,
        len: usize,
    ) -> Result<(), Stale> {
        span(from, len, old.size())?;
        span(to, len, new.size())?;
        if old == new || !old.usage().contains(wgpu::BufferUsages::COPY_SRC) {
            return Err(trace::stale("record_relocate"));
        }
        for at in (0..len).step_by(CHUNK_BYTES) {
            let n = (len - at).min(CHUNK_BYTES);
            let mut enc = self.encoder()?;
            enc.copy_buffer_to_buffer(old, (from + at) as u64, new, (to + at) as u64, n as u64);
            self.copies.relocate(n, enc.finish())?;
        }
        Ok(())
    }

    pub(super) fn model(
        &mut self,
        dst: &wgpu::Buffer,
        offset: usize,
        r: std::ops::Range<usize>,
    ) -> Result<(), Stale> {
        self.memory.host(128)?;
        self.memory.blocks.push_back(Block {
            dst: dst.clone(),
            offset,
            next: 0,
            data: Data::Model(r.start, r.end),
        });
        Ok(())
    }

    pub(super) fn indices(&mut self, dst: &wgpu::Buffer, v: Vec<u32>, charge: Charge) -> Result<(), Stale> {
        self.memory.host(128)?;
        self.memory.blocks.push_back(Block {
            dst: dst.clone(),
            offset: 0,
            next: 0,
            data: Data::Indices(v, charge),
        });
        Ok(())
    }

    pub(in crate::viewer) fn patch(
        &mut self,
        dst: &wgpu::Buffer,
        offset: usize,
        bytes: &[u8],
    ) -> Result<(), Stale> {
        span(offset, bytes.len(), dst.size())?;
        if !dst.usage().contains(wgpu::BufferUsages::COPY_DST) {
            return Err(trace::stale("record_patch"));
        }
        for (i, part) in bytes.chunks(CHUNK_BYTES).enumerate() {
            let b = self.stage(part)?;
            let mut enc = self.encoder()?;
            enc.copy_buffer_to_buffer(&b, 0, dst, (offset + i * CHUNK_BYTES) as u64, part.len() as u64);
            self.copies.patch(part.len(), enc.finish())?;
        }
        Ok(())
    }

    pub(super) fn defer(&mut self, dst: &wgpu::Texture, mip: u32, image: Arc<Texture>) -> Result<(), Stale> {
        if mip >= dst.mip_level_count()
            || image.w != (dst.width() >> mip).max(1) as usize
            || image.h != (dst.height() >> mip).max(1) as usize
            || image.w.checked_mul(image.h) != Some(image.rgba.len())
        {
            return Err(trace::stale("record_defer"));
        }
        self.memory.host(256)?;
        self.memory.planes.push_back(Plane {
            dst: dst.clone(),
            mip,
            image,
            next: 0,
        });
        Ok(())
    }

    pub(in crate::viewer) fn image(
        &mut self,
        dst: &wgpu::Texture,
        layer: u32,
        mip: u32,
        pixels: &[[u8; 4]],
    ) -> Result<(), Stale> {
        if mip >= dst.mip_level_count()
            || layer >= dst.depth_or_array_layers()
            || !dst.usage().contains(wgpu::TextureUsages::COPY_DST)
        {
            return Err(trace::stale("record_image"));
        }
        let w = (dst.width() >> mip).max(1) as usize;
        let h = (dst.height() >> mip).max(1) as usize;
        if w.checked_mul(h) != Some(pixels.len()) {
            return Err(trace::stale("record_image"));
        }
        self.rows(dst, layer, mip, pixels, w, 0, h)
    }

    fn rows(
        &mut self,
        dst: &wgpu::Texture,
        layer: u32,
        mip: u32,
        pixels: &[[u8; 4]],
        w: usize,
        start: usize,
        h: usize,
    ) -> Result<(), Stale> {
        let row = stride(w).ok_or_else(|| trace::stale("record_rows"))?;
        let lines = CHUNK_BYTES / row;
        let _scratch = HOST
            .reserve(row * lines.min(h))
            .ok_or_else(|| trace::stale("record_host"))?;
        let mut data = vec![0; row * lines.min(h)];
        for y in (start..start + h).step_by(lines) {
            let count = lines.min(start + h - y);
            let data = &mut data[..count * row];
            for (to, from) in data.chunks_exact_mut(row).zip(pixels[y * w..].chunks_exact(w)) {
                to[..w * 4].copy_from_slice(bytemuck::cast_slice(from));
            }
            let b = self.stage(data)?;
            let mut enc = self.encoder()?;
            let layout = wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row as u32),
                rows_per_image: Some(count as u32),
            };
            enc.copy_buffer_to_texture(
                wgpu::TexelCopyBufferInfo { buffer: &b, layout },
                wgpu::TexelCopyTextureInfo {
                    texture: dst,
                    mip_level: mip,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: y as u32,
                        z: layer,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width: w as u32,
                    height: count as u32,
                    depth_or_array_layers: 1,
                },
            );
            self.copies.patch(data.len(), enc.finish())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn padded_rows_and_ranges_never_exceed_a_chunk_or_bank() {
        for w in [1, 3, 64, 65, 1254, 512, 2048, 8192] {
            let row = stride(w).unwrap();
            assert!(row >= w * 4 && row % 256 == 0);
            assert!(CHUNK_BYTES / row * row <= CHUNK_BYTES);
        }
        assert_eq!(stride(usize::MAX), None);
        assert_eq!(stride(CHUNK_BYTES), None);
        assert_eq!(span(4, 4, 8), Ok(()));
        assert_eq!(span(4, 8, 8), Err(Stale));
        assert_eq!(span(usize::MAX - 3, 4, u64::MAX), Err(Stale));
        assert_eq!(span(1, 4, 8), Err(Stale));
    }
}
