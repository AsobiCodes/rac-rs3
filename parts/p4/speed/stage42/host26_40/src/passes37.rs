fn group(d: &Device, layout: &BindGroupLayout, resources: Vec<(u32, Res)>) -> BindGroup {
    let entries: Vec<_> = resources
        .into_iter()
        .map(|(binding, resource)| BindGroupEntry { binding, resource })
        .collect();
    d.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}
fn cp_pipeline(
    d: &Device,
    m: &ShaderModule,
    name: &str,
) -> ComputePipeline {
    let p = crate::programs::compute(d, &ComputePipelineDescriptor {
        label: Some(name),
        layout: None,
        module: m,
        entry_point: Some(name),
        compilation_options: Default::default(),
        cache: None,
    });
    p
}
fn cp(
    d: &Device,
    m: &ShaderModule,
    name: &str,
    res: Vec<(u32, Res)>,
) -> (ComputePipeline, BindGroup) {
    let p = cp_pipeline(d, m, name);
    let b = group(d, &p.get_bind_group_layout(0), res);
    (p, b)
}
fn rp_pipeline(
    d: &Device,
    m: &ShaderModule,
    vs: &str,
    fs: &str,
    _alpha: bool,
) -> RenderPipeline {
    let layout = VertexBufferLayout {
        array_stride: 32,
        step_mode: VertexStepMode::Vertex,
        attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x2,2=>Unorm8x4,3=>Snorm8x4],
    };
    let source=VertexBufferLayout {
        array_stride:64,step_mode:VertexStepMode::Vertex,
        attributes:&vertex_attr_array![0=>Float32x3,1=>Float32x2,2=>Float32x3,3=>Float32x4],
    };
    let bufs = [Some(if vs=="distant" {source} else {layout})];
    let target = ColorTargetState {
        format: TextureFormat::Rgba32Uint,
        blend: None,
        write_mask: ColorWrites::ALL,
    };
    let marked=fs=="moving_late";
    let targets=[
        Some(target),
        Some(ColorTargetState {format:TextureFormat::Rg16Float,blend:None,write_mask:ColorWrites::ALL}),
        Some(ColorTargetState {format:TextureFormat::R8Unorm,blend:None,write_mask:ColorWrites::RED}),
    ];
    let p = crate::programs::render(d, &RenderPipelineDescriptor {
        label: Some(fs),
        layout: None,
        vertex: VertexState {
            module: m,
            entry_point: Some(vs),
            buffers: &bufs,
            compilation_options: Default::default(),
        },
        fragment: Some(FragmentState {
            module: m,
            entry_point: Some(fs),
            targets: &targets[..if marked {3} else {2}],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
        depth_stencil: Some(DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(CompareFunction::Greater),
            stencil: Default::default(),
            bias: Default::default(),
        }),
    });
    p
}
fn rp(
    d: &Device,
    m: &ShaderModule,
    vs: &str,
    fs: &str,
    _alpha: bool,
    res: Vec<(u32, Res)>,
) -> (RenderPipeline, BindGroup) {
    let p = rp_pipeline(d, m, vs, fs, _alpha);
    let b = group(d, &p.get_bind_group_layout(0), res);
    (p, b)
}
fn compute(e: &mut CommandEncoder, pass: &(ComputePipeline, BindGroup), x: u32, y: u32) {
    let mut p = e.begin_compute_pass(&ComputePassDescriptor::default());
    p.set_pipeline(&pass.0);
    p.set_bind_group(0, &pass.1, &[]);
    p.dispatch_workgroups(x, y, 1);
}

