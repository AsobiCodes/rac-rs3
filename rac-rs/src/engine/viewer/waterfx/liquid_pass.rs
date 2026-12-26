//! A second water pipeline using this view's existing room and actor TLAS.
//! Only the bindings are cached. Every hit reads the current scene and pose.
use crate::viewer::{registry, studio};
use wgpu::*;

#[path = "liquid_source.rs"]
mod liquid_source;

pub(super) struct LiquidPass {
    layout: BindGroupLayout,
    pipe: RenderPipeline,
    bound: Option<(Buffer, BindGroup)>,
}

impl LiquidPass {
    pub(super) fn new(
        device: &Device, common: &BindGroupLayout, format: TextureFormat, source: String,
    ) -> Option<Self> {
        if std::env::var("RAC_LIQUID_RT").as_deref() == Ok("0")
            || std::env::var("RAC_STUDIO_RT").as_deref() == Ok("0")
            || !crate::looks::get().advanced_liquids
            || !studio::trace::enabled(device)
            || std::env::var_os("RAC_WATER_DBG").is_some()
        {
            return None;
        }
        let Some(text) = liquid_source::specialize(source) else {
            eprintln!("liquids: water source changed, keeping standard water");
            return None;
        };
        let text = super::currents::shade(text);
        // An optional pipeline failure must not disable the parent Water
        // pass. The parent already has a guard around its own resources.
        let oom = device.push_error_scope(ErrorFilter::OutOfMemory);
        let internal = device.push_error_scope(ErrorFilter::Internal);
        let validation = device.push_error_scope(ErrorFilter::Validation);
        let resource = |binding, ty| BindGroupLayoutEntry {
            binding, ty, count: None, visibility: ShaderStages::FRAGMENT,
        };
        let data = || BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let label = Some("liquid reflections");
        let layout = registry::group(device, &BindGroupLayoutDescriptor {
            label,
            entries: &[
                resource(13, data()),
                resource(14, BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2Array, multisampled: false,
                }),
                resource(15, BindingType::AccelerationStructure { vertex_return: false }),
                resource(16, data()),
            ],
        });
        let pl = registry::layout(device, &PipelineLayoutDescriptor {
            label, bind_group_layouts: &[Some(common), Some(&layout)], immediate_size: 0,
        });
        let shader = registry::shader(device, ShaderModuleDescriptor {
            label, source: ShaderSource::Wgsl(crate::devtune::wgsl("liquid reflections", text.into())),
        });
        let pipe = registry::render(device, &RenderPipelineDescriptor {
            label, layout: Some(&pl),
            vertex: VertexState {
                module: &shader, entry_point: Some("vs_full"),
                compilation_options: Default::default(), buffers: &[],
            },
            fragment: Some(FragmentState {
                module: &shader, entry_point: Some("fs_water"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format, blend: None, write_mask: ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
            multiview_mask: None, cache: None,
        });
        let errors = [pollster::block_on(validation.pop()), pollster::block_on(internal.pop()),
            pollster::block_on(oom.pop())];
        if let Some(error) = errors.into_iter().flatten().next() {
            if std::env::var("RAC_PIPE_STRICT").as_deref() == Ok("1") {
                panic!("liquids: reflection pipeline rejected {error}");
            }
            eprintln!("liquids: reflection pipeline rejected, retaining standard water {error}");
            return None;
        }
        Some(Self { layout, pipe, bound: None })
    }

    fn attach(&mut self, device: &Device, art: &studio::Bindings) {
        // Bindings::new creates one lights buffer for each matching set of
        // material atlas, light data and acceleration structures.
        if self.bound.as_ref().is_some_and(|(key, _)| key == &art.lights) { return; }
        self.bound = None;
        let Some(trace) = &art.trace else { return };
        if art.room_tag.is_none() || art.lights.size() < 1040 * 16 { return; }
        let mut entries = Vec::with_capacity(8);
        trace.bind(&mut entries);
        entries.retain(|e| matches!(e.binding, 15 | 16));
        // A scene with no room.rt uses a one-triangle placeholder.
        let real = entries.iter().any(|e| e.binding == 16 &&
            matches!(&e.resource, BindingResource::Buffer(b) if b.buffer.size() > 16));
        if !real || entries.len() != 2 { return; }
        entries.push(BindGroupEntry { binding: 13, resource: art.lights.as_entire_binding() });
        entries.push(BindGroupEntry { binding: 14, resource: BindingResource::TextureView(&art.materials) });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("liquid room and moving surfaces"), layout: &self.layout, entries: &entries,
        });
        eprintln!("liquids: current room and actor RT on level {:?}", art.level);
        self.bound = Some((art.lights.clone(), group));
    }

    pub(super) fn select(&self, pass: &mut RenderPass<'_>) -> bool {
        let Some((_, group)) = &self.bound else { return false };
        pass.set_pipeline(&self.pipe);
        pass.set_bind_group(1, group, &[]);
        true
    }
}

impl super::WaterFx {
    pub(in crate::viewer) fn liquid_layout(&self) -> Option<&BindGroupLayout> {
        self.liquid_pass.as_ref().map(|pass| &pass.layout)
    }

    pub(in crate::viewer) fn liquid_group(&self) -> Option<&BindGroup> {
        self.liquid_pass.as_ref()?.bound.as_ref().map(|(_, view)| view)
    }

    pub(in crate::viewer) fn has_liquid_rays(&self) -> bool {
        self.liquid_pass.as_ref().is_some_and(|rt|rt.bound.is_some())
    }

    pub(in crate::viewer) fn liquid_room(
        &mut self, device: &Device, art: &studio::Bindings, eligible: bool,
    ) {
        let Some(rt) = self.liquid_pass.as_mut() else { return; };
        if eligible { rt.attach(device, art); }
        else { rt.bound = None; }
    }
}
