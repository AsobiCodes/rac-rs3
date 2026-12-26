//! Optional update of the largest posed triangle block. wgpu 30.0.1 only
//! rebuilds on PreferUpdate. Keep the ordinary wgpu TLAS build, descriptors,
//! state transitions and buffer lifetime tracking. Record the single in-place
//! BLAS update through its Vulkan HAL while all handles are borrowed.
use super::{Block, Span};
use ash::vk;
use wgpu::{hal::{self,api::Vulkan,Device as _,CommandEncoder as _},
    AccelerationStructureFlags as A, Buffer, BufferUses as U, Device};
const FLAGS:A=A::PREFER_FAST_TRACE.union(A::ALLOW_UPDATE);
const SCRATCH:u64=32*1024*1024;

pub(super) struct Refit {
    scratch:Buffer, offset:u64, seen:bool, limit:u32,
}

impl Refit {
    pub(super) fn new(dev:&Device)->Option<Self>{
        let limit=crate::devtune::f32("studio_pose_refit",0.).clamp(0.,120.) as u32;
        if limit==0 || dev.limits().max_buffer_size<SCRATCH{return None;}
        // BLAS_INPUT requests device-address support. STORAGE is required
        // for the Vulkan scratch buffer. Reserve headroom for alignment.
        let scratch=dev.create_buffer(&wgpu::BufferDescriptor{
            label:Some("pose refit scratch"),size:SCRATCH,
            usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::BLAS_INPUT,
            mapped_at_creation:false,
        });
        let offset=alignment_offset(dev,&scratch)?;
        Some(Self{scratch,offset,seen:false,limit})
    }
    pub(super) fn mesh(dev:&Device,n:usize)->wgpu::Blas{
        dev.create_blas(&wgpu::CreateBlasDescriptor{
            label:Some("refittable skinned geometry"),
            flags:FLAGS,update_mode:wgpu::AccelerationStructureUpdateMode::Build,
        },wgpu::BlasGeometrySizeDescriptors::Triangles{
            descriptors:vec![super::size(super::POS_LIMIT,Some(n))],
        })
    }

    pub(super) fn eligible(block:&Block,next:&Span,points:&[[f32;3]])->bool{
        block.refittable && next.faces.len()>=32768 &&
            next.faces==block.span.faces && next.points==block.span.points &&
            points.len()==next.points.len() && !next.points.is_empty()
    }

    // The caller has compared the complete previous index range and both
    // spans. The input assembly refuses NaN vertices, so an update cannot
    // activate or deactivate a triangle. Nothing outside the original span
    // is reachable by these indices.
    pub(super) fn record(&mut self,dev:&Device,enc:&mut wgpu::CommandEncoder,
        block:&mut Block,vertices:&Buffer,indices:&Buffer)->Option<wgpu::CommandBuffer>{
        if block.age>=self.limit{return None;}
        // wgpu-core records ordinary operations lazily. Raw and ordinary
        // encoding must never share an encoder, even between passes.
        let mut native=dev.create_command_encoder(&wgpu::CommandEncoderDescriptor{label:Some("pose refit")});
        let raw=self.prepare(dev,enc,&mut native,block,vertices,indices)?;
        if raw && !self.seen{
            self.seen=true;
            eprintln!("studio: pose-only Vulkan refit active, {} triangles, interval {}",block.span.faces.len(),self.limit);
        }
        raw.then(||native.finish())
    }
    fn prepare(&self,dev:&Device,enc:&mut wgpu::CommandEncoder,native:&mut wgpu::CommandEncoder,
        block:&mut Block,vertices:&Buffer,indices:&Buffer)->Option<bool>{
        let span=&block.span;
        let size=super::size(span.points.end,Some(span.faces.len()));
        // Input uploads occur on the same queue. These three resources are
        // tracked by the encoder until GPU completion. The TLAS build right
        // after this command references the same BLAS and tracks it as well.
        enc.transition_resources([
            wgpu::BufferTransition{buffer:vertices,state:U::BOTTOM_LEVEL_ACCELERATION_STRUCTURE_INPUT},
            wgpu::BufferTransition{buffer:indices,state:U::BOTTOM_LEVEL_ACCELERATION_STRUCTURE_INPUT},
            wgpu::BufferTransition{buffer:&self.scratch,state:U::ACCELERATION_STRUCTURE_SCRATCH},
        ].into_iter(),std::iter::empty());
        // SAFETY: all resources belong to dev. HAL guards are kept for the
        // entire recording. The same geometry as the initial build is used,
        // with a single indexed primitive range, no transform, and an aligned
        // scratch allocation checked against this exact update's size.
        unsafe {
            let device=dev.as_hal::<Vulkan>()?;
            let v=vertices.as_hal::<Vulkan>()?;
            let i=indices.as_hal::<Vulkan>()?;
            let scratch=self.scratch.as_hal::<Vulkan>()?;
            let blas=block.object.as_hal::<Vulkan>()?;
            let entries=hal::AccelerationStructureEntries::Triangles(vec![
                hal::AccelerationStructureTriangles{
                    vertex_buffer:Some(&*v),vertex_format:size.vertex_format,
                    first_vertex:0,vertex_count:size.vertex_count,vertex_stride:12,
                    indices:Some(hal::AccelerationStructureTriangleIndices{
                        format:wgpu::IndexFormat::Uint32,buffer:Some(&*i),
                        offset:u32::try_from(span.faces.start*12).ok()?,count:size.index_count?,
                    }),transform:None,flags:size.flags,
                }]);
            let need=device.get_acceleration_structure_build_sizes(
                &hal::GetAccelerationStructureBuildSizesDescriptor{entries:&entries,flags:FLAGS});
            if need.update_scratch_size==0 || need.update_scratch_size>SCRATCH.checked_sub(self.offset)?{return None;}
            let job=hal::BuildAccelerationStructureDescriptor{
                entries:&entries,mode:hal::AccelerationStructureBuildMode::Update,
                flags:FLAGS,source_acceleration_structure:Some(&*blas),destination_acceleration_structure:&*blas,
                scratch_buffer:&*scratch,scratch_buffer_offset:self.offset,
            };
            // Serialize earlier TLAS builds, ray reads and any previous
            // update before mutating this BLAS, then publish to the TLAS.
            use hal::AccelerationStructureUses as S;
            let read=S::SHADER_INPUT|S::BUILD_INPUT;
            let write=S::BUILD_OUTPUT;
            let barrier=|from,to|hal::AccelerationStructureBarrier{usage:hal::StateTransition{from,to}};
            Some(native.as_hal_mut::<Vulkan,_,_>(|inner|{
                let Some(raw)=inner else{return false;};
                raw.place_acceleration_structure_barrier(barrier(read|write,S::BUILD_INPUT|write));
                raw.build_acceleration_structures(1,[job]);
                raw.place_acceleration_structure_barrier(barrier(write,S::BUILD_INPUT));
                true
            }))
        }
    }
}

fn alignment_offset(dev:&Device,scratch:&Buffer)->Option<u64>{
    // SAFETY: same-device buffer, address usage from BLAS_INPUT. Both
    // extension functions are used only on the enabled Vulkan RT path.
    unsafe{
        let raw=dev.as_hal::<Vulkan>()?;
        let buf=scratch.as_hal::<Vulkan>()?;
        let instance=raw.shared_instance().raw_instance();
        if !raw.enabled_device_extensions().iter().any(|e|e.to_bytes()==b"VK_KHR_buffer_device_address"){return None;}
        let mut rt=vk::PhysicalDeviceAccelerationStructurePropertiesKHR::default();
        let mut props=vk::PhysicalDeviceProperties2::default().push_next(&mut rt);
        instance.get_physical_device_properties2(raw.raw_physical_device(),&mut props);
        let align=u64::from(rt.min_acceleration_structure_scratch_offset_alignment);
        if !align.is_power_of_two() || align>SCRATCH{return None;}
        let ext=ash::khr::buffer_device_address::Device::new(instance,raw.raw_device());
        let addr=ext.get_buffer_device_address(&vk::BufferDeviceAddressInfo::default().buffer(buf.raw_handle()));
        (addr!=0).then_some(addr.wrapping_neg()&(align-1))
    }
}
