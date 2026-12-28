//! A conservative zero test for the installed horizontal glare streak.
//! At most 4096 x 4096 texels in bloom level zero. Other sizes use the
//! original samples. The shader never changes the core, veil or reflections.
use crate::viewer::{pipe_guard, registry};
use wgpu::{Buffer, BufferUsages as Use, Device};
const CAPACITY: u64 = 256 * 1024 * 4;
const NAME: &str = "glare footprint";
const SLOT: u32 = 15;

pub(super) struct Mask {
    pipe: wgpu::ComputePipeline,
    marks: Buffer,
}
fn matches(text: &str) -> bool {
    if !text.contains("const AT_WIDE_PUPIL:bool=false;") { return false; }
    for (entry, expected) in [("fn at_glare_sample(", 0xd710e9ad70b22935u64),
                              ("fn at_optics(", 0x2cf42a4dd8ca4693)] {
        let Some(start) = text.find(entry) else { return false; };
        let Some(end) = text[start..].find("\n}") else { return false; };
        let hash = text[start..start+end+2].bytes().fold(0xcbf29ce484222325u64,
            |h,b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
        if hash != expected { return false; }
    }
    true
}

impl Mask {
    pub(super) fn new(d: &Device, text: &str) -> Option<Self> {
        use std::sync::atomic::{AtomicBool, Ordering};
        static REFUSED: AtomicBool = AtomicBool::new(false);
        if crate::devtune::f32("glare_tiles", 0.) <= 0.5 || REFUSED.load(Ordering::Acquire)
            || std::env::var_os("RAC_WGSL_DIR").is_some() || !matches(&text.replace("\r\n","\n")) {
            return None;
        }
        let l = d.limits();
        if l.max_bindings_per_bind_group <= SLOT || l.max_storage_buffers_per_shader_stage < 4
            || u64::from(l.max_storage_buffer_binding_size) < CAPACITY || l.max_buffer_size < CAPACITY
            || l.max_compute_workgroups_per_dimension < 1024 || l.max_compute_invocations_per_workgroup < 64
            || l.max_compute_workgroup_size_x < 16 || l.max_compute_workgroup_size_y < 4 { return None; }
        let result = pipe_guard::optional(d, NAME, || {
            let code = crate::devtune::wgsl(NAME, include_str!("glare.wgsl").into());
            let module = registry::shader(d, wgpu::ShaderModuleDescriptor {
                label: Some(NAME), source: wgpu::ShaderSource::Wgsl(code),
            });
            let pipe = registry::compute(d, &wgpu::ComputePipelineDescriptor {
                label: Some(NAME), layout: None, entry_point: Some("mark_glare"), module: &module,
                compilation_options: Default::default(), cache: None,
            });
            let marks = d.create_buffer(&wgpu::BufferDescriptor {
                label: Some(NAME), size: CAPACITY, usage: Use::STORAGE | Use::COPY_DST, mapped_at_creation: false,
            });
            Self { pipe, marks }
        });
        if result.is_none() { REFUSED.store(true, Ordering::Release); }
        result
    }

    pub(super) fn bind(&self, d:&Device, level:&wgpu::TextureView) -> wgpu::BindGroup {
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(NAME), layout: &self.pipe.get_bind_group_layout(0), entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(level) },
                wgpu::BindGroupEntry { binding: 1, resource: self.marks.as_entire_binding() },
            ],
        })
    }

    pub(super) fn encode(&self, e:&mut wgpu::CommandEncoder, group:&wgpu::BindGroup, (w,h):(u32,u32)) {
        if w == 0 || h == 0 || w > 8192 || h > 8192 || (w|h)&1 != 0 { return; }
        let (x,y) = (w.div_ceil(32), h.div_ceil(8));
        e.clear_buffer(&self.marks, 0, Some(4 * u64::from(x*y)));
        let mut pass = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(NAME), timestamp_writes: crate::viewer::passtime::cw(NAME),
        });
        pass.set_pipeline(&self.pipe);
        pass.set_bind_group(0,group,&[]);
        pass.dispatch_workgroups(x,y,1);
    }

    pub(super) fn layout() -> wgpu::BindGroupLayoutEntry {
        wgpu::BindGroupLayoutEntry {
            binding: SLOT, visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset:false, min_binding_size:None },
            count: None,
        }
    }

    pub(super) fn entry(&self) -> wgpu::BindGroupEntry<'_> {
        wgpu::BindGroupEntry { binding: SLOT, resource: self.marks.as_entire_binding() }
    }
}

// Install after any source-identity checks, independently for each pipeline.
pub(super) fn source(text: String, mask: &Option<Mask>) -> String {
    if mask.is_none() { return text; }
    let mut s = text.replace("\r\n", "\n");
    if !matches(&s) { return text; }
    let at = s.find("fn at_optics(").unwrap();
    let Some(a) = s[at..].find("for(var j=0;j<taps;j++){") else { return text; };
    let Some(b) = s[at..].find("let radiance=streak/") else { return text; };
    if b < a { return text; }
    s.insert_str(at + b, "}\n    ");
    s.insert_str(at + a, "if (glare_needed(coord)) {\n    ");
    s.push_str(r#"
@group(0) @binding(15) var<storage,read> glare_tiles:array<u32>;
fn glare_needed(coord:vec2i)->bool {
    let dim=textureDimensions(bloom_in);
    if(any(dim>vec2u(4096u)) || any(vec2f(dim*2u)!=p.size.xy)
        || any(vec2u(coord)>=dim*2u)){return true;}
    let tile=vec2u(coord)/vec2u(32u,8u);
    return glare_tiles[tile.x + tile.y*((dim.x+15u)/16u)]!=0u;
}
"#);
    s
}
