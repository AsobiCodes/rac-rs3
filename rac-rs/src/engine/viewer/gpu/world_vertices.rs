//! Layer replacement removes faces before batching. Keep only the vertices
//! still indexed by the world, in source order so relights stay contiguous.
use super::{GatedQueue, Vertex};
use std::ops::Range;

fn enabled(level: usize) -> bool {
    #[cfg(feature = "scene-winner")]
    {
        crate::viewer::gpu_lost::new_look_only()
            && crate::viewer::studio::winner::selected(level)
            && crate::devtune::f32("vram_world", 0.) > 0.5
    }
    #[cfg(not(feature = "scene-winner"))]
    { let _ = level; false }
}

fn remap(count: usize, indices: &mut [u32]) -> Option<Vec<u32>> {
    let mut rank = vec![u32::MAX; count];
    for &i in indices.iter() {
        *rank.get_mut(i as usize)? = 0;
    }
    if !rank.contains(&u32::MAX) { return None; }
    let mut source = Vec::new();
    for (i, dst) in rank.iter_mut().enumerate() {
        if *dst != u32::MAX {
            *dst = source.len() as u32;
            source.push(i as u32);
        }
    }
    for i in indices { *i = rank[*i as usize]; }
    Some(source)
}

pub(super) fn pack(level: usize, vertices: &[Vertex], indices: &mut [u32], out: &mut Option<Vec<u32>>) -> Option<Vec<Vertex>> {
    if !enabled(level) { return None; }
    let source = remap(vertices.len(), indices)?;
    eprintln!("memory: world kept {} of {} vertices", source.len(), vertices.len());
    let gpu = source.iter().map(|&i| vertices[i as usize]).collect();
    *out = Some(source);
    Some(gpu)
}

pub(super) fn relight(queue: &GatedQueue, buffer: &wgpu::Buffer, vertices: &[Vertex], source: &[u32], range: Range<usize>) {
    let first = source.partition_point(|&i| (i as usize) < range.start);
    let end = source.partition_point(|&i| (i as usize) < range.end);
    if first == end { return; }
    let offset = (first * std::mem::size_of::<Vertex>()) as u64;
    let packed;
    let slice = if end-first == range.len() {
        &vertices[range]
    } else {
        packed = source[first..end].iter().map(|&i| vertices[i as usize]).collect::<Vec<_>>();
        &packed[..]
    };
    queue.write_buffer(buffer, offset, bytemuck::cast_slice(slice));
}

#[cfg(test)]
mod tests {
    use super::remap;

    #[test]
    fn keeps_draw_order_and_shared_vertices() {
        let mut ix = [7, 2, 4, 4, 2, 1];
        let src = remap(9, &mut ix).unwrap();
        assert_eq!(src, [1, 2, 4, 7]);
        assert_eq!(ix.map(|i| src[i as usize]), [7, 2, 4, 4, 2, 1]);
        assert_eq!(remap(4, &mut []), Some(Vec::new()));
        assert_eq!(remap(2, &mut [1, 0]), None);
        let mut invalid = [1, 3];
        assert_eq!(remap(2, &mut invalid), None);
        assert_eq!(invalid, [1, 3]);
    }
}
