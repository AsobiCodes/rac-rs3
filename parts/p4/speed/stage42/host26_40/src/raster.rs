use super::*;

impl SceneInputs {
    /// Split the static pass and reject occluded solid instances with this
    /// frame's depth. Enable before Renderer construction. No frame history.
    pub fn enable_raster_culling(&mut self) {
        self.geometry.insert("raster_culling".into(), Vec::new());
    }
}

// Compute bounds once from the actual indexed positions. Some packet bounds
// are fit to a different tier. Leave mixed and empty batches alone.
pub(super) fn boxes(d: &Device, data: &Data) -> Buffer {
    let v: &[[f32; 8]] = bytemuck::cast_slice(&data["vertices"]);
    let indices: &[u32] = bytemuck::cast_slice(&data["indices"]);
    let batches: &[[u32; 4]] = bytemuck::cast_slice(&data["batches"]);
    let mut bounds = vec![[0f32; 8]; batches.len()];
    for (&[start, count, leaves, _], out) in batches.iter().zip(&mut bounds) {
        if (count==0)==(leaves==0) {continue;}
        let count=count+leaves;
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for &idx in &indices[start as usize..start as usize + count as usize] {
            let p = &v[idx as usize];
            for j in 0..3 {
                lo[j] = lo[j].min(p[j]);
                hi[j] = hi[j].max(p[j]);
            }
        }
        for j in 0..3 {
            out[j] = (lo[j] + hi[j]) * 0.5;
            out[4+j] = (hi[j] - lo[j]) * 0.5;
        }
        out[3] = 1.;
    }
    d.create_buffer_init(&util::BufferInitDescriptor {
        label: Some("static batch bounds"),
        contents: bytemuck::cast_slice(&bounds),
        usage: BufferUsages::STORAGE,
    })
}

impl SceneInputs {
    /// Allow early depth rejection for static opaque draws only. The original
    /// shader remains available for any frame with equipment-tagged scenery.
    pub fn enable_opaque_depth(&mut self) {
        self.geometry.insert("opaque_depth".into(), Vec::new());
    }
}

pub(super) fn slots(data: &Data) -> Vec<usize> {
    let v: &[[f32; 8]] = bytemuck::cast_slice(&data["vertices"]);
    let mut used = [false; 2048];
    for vert in v {
        let slot = vert[3] as usize;
        if slot >= used.len() { return Vec::new(); }
        used[slot] = true;
    }
    (0..used.len()).filter(|&i| used[i]).collect()
}


// A fixture toggle changes dist.w, never batch membership. Build the immutable
// list for each tier once, in source instance order. Schedule small populations
// first so split_opaque gets a broad prefix. Group by power-of-two capacity,
// keeping source order within a group. For singletons only, put broad
// occluders first by largest face of the world-space visibility box.
pub(super) fn candidates(d: &Device, data: &Data, nl: u32) -> Buffer {
    let batches: &[[u32; 4]] = bytemuck::cast_slice(&data["batches"]);
    let items: &[[f32; 24]] = bytemuck::cast_slice(&data["instances"]);
    let mut next: Vec<_> = batches.iter().map(|b| b[3]).collect();
    let mut area = vec![0f32; batches.len()];
    let mut ids = vec![0u32; nl as usize];
    for (id, item) in items.iter().enumerate() {
        let base = item[15] as usize;
        let (x, y, z) = (item[16], item[17], item[18]);
        let face = (x * y).max(x * z).max(y * z);
        for k in base..base + item[22] as usize {
            ids[next[k] as usize] = id as u32;
            next[k] += 1;
            area[k] = area[k].max(face);
        }
    }
    for (k, end) in next.iter_mut().enumerate() {
        assert_eq!(*end, batches.get(k + 1).map_or(nl, |b| b[3]));
        *end = (*end - batches[k][3]).next_power_of_two();
        if *end != 1 { area[k] = 0.; }
    }
    let mut order: Vec<_> = (0..batches.len()).collect();
    order.sort_by(|&a, &b| {
        next[a].cmp(&next[b]).then_with(|| area[b].total_cmp(&area[a]))
    });
    ids.extend(order.into_iter().map(|i| i as u32));
    d.create_buffer_init(&util::BufferInitDescriptor {
        label: Some("static batch candidates and draw order"),
        contents: bytemuck::cast_slice(&ids),
        usage: BufferUsages::STORAGE,
    })
}

impl Renderer {
    pub(super) fn visibility_pass(e:&mut CommandEncoder, first:Option<&Buffer>, split:bool, gb:&TextureView,
        velocity:&TextureView, depth:&TextureView, geo:&Buffer, ix:&Buffer, args:&Buffer, nb:u32,
        solid:&DrawJob, leaves:&DrawJob, cnt:&Buffer, timing:Option<(&QuerySet,u32)>,
        dynamic:&Option<MovingMesh>, child:&Option<ChildMesh>, live_end:[u32;2], distant:&Distant) {
        let resume = first.is_none() && split;
        let mut p = e.begin_render_pass(&RenderPassDescriptor {
            label: Some("visibility"), color_attachments: &[
                Some(RenderPassColorAttachment {
                    view: &gb,
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: if resume { LoadOp::Load } else { LoadOp::Clear(Color::TRANSPARENT) },
                        store: StoreOp::Store,
                    },
                }),
                Some(RenderPassColorAttachment {
                    view: &velocity,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: if resume { LoadOp::Load } else { LoadOp::Clear(Color::TRANSPARENT) },
                        store: StoreOp::Store,
                    },
                }),
            ],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(Operations {
                    load: if resume { LoadOp::Load } else { LoadOp::Clear(0.) },
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        p.set_vertex_buffer(0, geo.slice(..));
        p.set_index_buffer(ix.slice(..), IndexFormat::Uint32);
        if let Some(limit) = first {
            p.set_pipeline(&solid.0);
            p.set_bind_group(0, &solid.1, &[]);
            p.multi_draw_indexed_indirect_count(&args, 0, limit, 0, nb);
            return;
        }
        for (i, pair) in [solid, leaves].into_iter().enumerate() {
            p.set_pipeline(&pair.0);
            p.set_bind_group(0, &pair.1, &[]);
            p.multi_draw_indexed_indirect_count(&args, i as u64 * nb as u64 * 20, &cnt, i as u64 * 4, nb);
        }

        distant.draw(&mut p);
        if let Some((set, base)) = timing {
            p.write_timestamp(set, base + 5);
        }
        if let Some((_, _, posed, iv, _, raster, _, count, _)) = dynamic {
            p.set_pipeline(&raster.0);
            p.set_bind_group(0, &raster.1, &[]);
            p.set_vertex_buffer(0, posed.slice(..));
            p.set_index_buffer(iv.slice(..), IndexFormat::Uint32);
            p.draw_indexed(0..(*count).min(live_end[1]), 0, 0..1);
        }
        if let Some((_,draw,posed,iv,_,count,end)) = child {
            if live_end[0]>=*end && live_end[1]>0 {
                p.set_pipeline(&draw.0);
                p.set_bind_group(0,&draw.1,&[]);
                p.set_vertex_buffer(0,posed.slice(..));
                p.set_index_buffer(iv.slice(..),IndexFormat::Uint32);
                p.draw_indexed(0..*count,0,0..1);
            }
        }
    }
}
