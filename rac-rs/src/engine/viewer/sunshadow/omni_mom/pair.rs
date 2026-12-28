//! The ordinary 256-texel fire shadow faces use four sub-directions.
//! Expand just that loop. Keep the four contributions in row order and
//! keep every downsample reading the stored, rounded Rgba16Float texels.
use super::{WGSL, conversion_bind, fire_mips};
use crate::viewer::registry;

pub(super) struct Pair {
	pub pipe: wgpu::ComputePipeline,
	pub bind: wgpu::BindGroup,
}

impl Pair {
	pub fn new(device: &wgpu::Device, ubuf: &wgpu::Buffer, atlas: &wgpu::TextureView, mip: &wgpu::TextureView) -> Option<Self> {
		use std::sync::atomic::{AtomicBool, Ordering};
		static REJECTED: AtomicBool = AtomicBool::new(false);
		if !fire_mips() || REJECTED.load(Ordering::Acquire) { return None; }
		let source = specialized()?;
		let value = crate::viewer::pipe_guard::optional(device, "fire conversion pair", ||
			Self::create(device, ubuf, atlas, mip, source));
		if value.is_none() { REJECTED.store(true, Ordering::Release); }
		value
	}

	fn create(device: &wgpu::Device, ubuf: &wgpu::Buffer, atlas: &wgpu::TextureView, mip: &wgpu::TextureView, source: String) -> Self {
		let label = Some("omni_mom_pair");
		let module = registry::shader(device, wgpu::ShaderModuleDescriptor {
			label, source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl("omni_mom_pair", source.into())),
		});
		let pipe = registry::compute(device, &wgpu::ComputePipelineDescriptor {
			label, layout: None, module: &module, entry_point: Some("cs_mom_pair"),
			compilation_options: Default::default(), cache: None,
		});
		// Auto-layout bind groups belong to the pipeline that made them.
		let bind = conversion_bind(device, &pipe, ubuf, atlas, mip);
		Self { pipe, bind }
	}
}

fn specialized() -> Option<String> {
	let (conv, _) = WGSL.split_once("// One mip level")?;
	let (head, rest) = conv.split_once("for (var j = 0u; j < n * n; j++) {")?;
	let (body, tail) = rest.split_once("\n\t}")?;
	let sub = "vec2<f32>(f32(j % n), f32(j / n)) + 0.5";
	if !head.contains("let n = u32(mu.q.z);") || !body.contains(sub) || !tail.contains("acc / f32(n * n)") {
		return None;
	}
	let mut out = head.replace("fn cs_mom(", "fn cs_mom_pair(").replace("let n = u32(mu.q.z);", "let n = 2u;");
	for xy in ["0.5, 0.5", "1.5, 0.5", "0.5, 1.5", "1.5, 1.5"] {
		out.push('{');
		out.push_str(&body.replace(sub, &format!("vec2<f32>({xy})")));
		out.push_str("\n\t}\n\t");
	}
	out.push_str(tail);
	Some(out)
}
