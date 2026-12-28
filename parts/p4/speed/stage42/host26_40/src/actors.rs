use super::*;

impl Renderer {
    pub(super) fn record_owned_mesh(e:&mut CommandEncoder, dynamic:&Option<MovingMesh>, owned:&Option<Tlas>){
        if let Some((Some(obj), desc, posed, _, _, _, _, _, Some(rays))) = dynamic {
            let entry = BlasBuildEntry {
                blas: obj,
                geometry: BlasGeometries::TriangleGeometries(vec![BlasTriangleGeometry {
                    size: desc,
                    vertex_buffer: posed,
                    first_vertex: 0,
                    vertex_stride: 32,
                    index_buffer: Some(rays),
                    first_index: Some(0),
                    transform_buffer: None,
                    transform_buffer_offset: None,
                }]),
            };
            e.build_acceleration_structures([&entry], [owned.as_ref().unwrap()]);
        }
    }
    pub(super) fn actor_pipelines(
        d: &Device, data: &Data, room: &Data, views: &Vec<TextureView>, actors: bool, shared: Option<&Tlas>,
        joint_count: u32, skin: &ShaderModule, vis: &ShaderModule, frame: &Buffer, owned: &mut Option<Tlas>, (pages, sampler): (&Buffer, &Sampler),
    ) -> (
        Texture, Option<Buffer>, Option<Buffer>, Option<Buffer>, Option<MovingMesh>, Option<ChildMesh>, Option<Buffer>,
    ) {
        let ss = BufferUsages::STORAGE;
        let blob = |name: &str| data[name].as_slice();
        let buffer = |d: &Device, name: &str, usage| {
            d.create_buffer_init(&util::BufferInitDescriptor {
                label: Some(name),
                contents: blob(name),
                usage,
            })
        };
        let init = |bytes: &[u8], usage| {
            d.create_buffer_init(&util::BufferInitDescriptor {
                label: None,
                contents: bytes,
                usage,
            })
        };
        let update_mode = AccelerationStructureUpdateMode::Build;
        let u = || frame.as_entire_binding();
        let buf = Buffer::as_entire_binding;
        let bank1 = views[1].texture().clone();
        let mut skip_mask = None;
        let mut bind_handle = None;
        let mut index_handle = None;
        let mut joint_handle = None;
        let dynamic = if actors {
            let input = buffer(d, "skin", ss | BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
            bind_handle = Some(input.clone());
            let joints = if shared.is_some() {
                alloc(d, 80 * joint_count as u64, ss | BufferUsages::COPY_SRC | BufferUsages::COPY_DST)
            } else {
                buffer(d, "joints", ss | BufferUsages::COPY_SRC | BufferUsages::COPY_DST)
            };
            joint_handle = Some(joints.clone());
            let iv = buffer(
                d,
                "skin_indices",
                BufferUsages::INDEX | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            );
            index_handle = Some(iv.clone());
            // The engine supplies the complete TLAS for a shared room. The
            // optional secondary list below belongs solely to record_owned_mesh.
            let shared_indices = shared.is_some() && owned.is_none()
                && crate::programs::geology::tuned("shared_indices",0.)>0.5;
            let rays = (!shared_indices).then(||
                buffer(d, "skin_indices", BufferUsages::BLAS_INPUT | BufferUsages::COPY_DST));
            let nv = (input.size() / 64) as u32;
            let count = (iv.size() / 4) as u32;
            let posed = alloc(d, nv as u64 * 32, BufferUsages::VERTEX | ss | BufferUsages::BLAS_INPUT);
            let last = alloc(d, nv as u64 * 16, ss);
            let mut resources = vec![(0,u()),(1,buf(&input)),(2,buf(&joints)),(3,buf(&posed)),(4,buf(&last))];
            skip_mask = skin_tiles::buffer(d,nv);
            if let Some(b)=skip_mask.as_ref() { resources.push((5,buf(b))); }
            let skinning=cp(d,skin,"skin",resources);
            let raster = rp(d, &vis, "moving", "moving_cut", false, vec![(0, u()), (15, buf(&last)), (10, buf(pages)),
                (12, BindingResource::TextureView(&views[1])), (14, BindingResource::Sampler(sampler))]);
            let closed=cast_solid::closed::enabled();
            let entry=if closed {cast_solid::closed::ENTRY} else {"moving_solid"};
            let solid=(closed || cast_solid::enabled()).then(||rp(d,vis,"moving",entry,false,
                vec![(0,u()),(15,buf(&last))]));
            let mark=delta::requested().then(||rp(d,vis,"moving","moving_late",false,
                vec![(0,u()),(15,buf(&last)),(10,buf(pages)),(12,BindingResource::TextureView(&views[1])),
                    (14,BindingResource::Sampler(sampler))]));
            let raster=cast_solid::Pipes{cut:raster,solid,closed,mark};
            let descriptor = BlasTriangleGeometrySizeDescriptor {
                vertex_format: VertexFormat::Float32x3,
                vertex_count: nv,
                index_format: Some(IndexFormat::Uint32),
                index_count: Some(count),
                flags: AccelerationStructureGeometryFlags::OPAQUE,
            };
            let obj = owned.as_mut().map(|tlas| {
                let obj = d.create_blas(
                    &CreateBlasDescriptor {
                        label: Some("animated"),
                        flags: AccelerationStructureFlags::PREFER_FAST_BUILD,
                        update_mode,
                    },
                    BlasGeometrySizeDescriptors::Triangles {
                        descriptors: vec![descriptor.clone()],
                    },
                );
                tlas[1] = Some(TlasInstance::new(
                    &obj,
                    [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.],
                    1,
                    2,
                ));
                obj
            });
            Some((obj, descriptor, posed, iv, skinning, raster, nv, count, rays))
        } else {
            None
        };
        // A rigid child can share a parent palette without sharing its lifetime
        // with the host's variable-length moving draw buffer.
        let child = joint_handle.as_ref().and_then(|joints| {
            if room.contains_key("host_children") {return None;}
            let (bind, index, end) = response::attachment(&data)?;
            let input = init(&bind, ss);
            let iv = init(index, BufferUsages::INDEX);
            let n = (bind.len()/64) as u32;
            let posed = alloc(d, n as u64*32, BufferUsages::VERTEX | ss);
            let last = alloc(d, n as u64*16, ss);
            // The attachment has its own draw and no hidden spans.
            let fixed=skin_tiles::buffer(d,n);
            let mut res=vec![(0,u()),(1,buf(&input)),(2,buf(joints)),(3,buf(&posed)),(4,buf(&last))];
            if let Some(b)=fixed.as_ref() { res.push((5,buf(b))); }
            let sk=cp(d,skin,"skin",res);
            let draw = rp(d,&vis,"moving","moving_solid",false,vec![(0,u()),(15,buf(&last))]);
            Some((sk,draw,posed,iv,n,(index.len()/4) as u32,end))
        });
        (
        bank1, bind_handle, index_handle, joint_handle, dynamic, child, skip_mask,
        )
    }
}
