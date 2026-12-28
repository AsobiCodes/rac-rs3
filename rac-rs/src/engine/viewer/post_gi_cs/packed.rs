//! C7 with a two-word geometry texel. Apply only after gi_wave has
//! interleaved its reads: the serial and four-tap forms use the same
//! local ns and qs inside the valid sample's weight calculation.
use super::{GEO_FORMAT, GEO_WGSL, GI_NORMAL_FORMAT, body, swap};
use wgpu::TextureFormat;

pub(super) const FORMAT: TextureFormat = TextureFormat::Rg32Float;

pub(super) fn select(text: String) -> (String, TextureFormat) {
	if crate::devtune::f32("gi_packed", 0.) > 0.5
		&& GI_NORMAL_FORMAT == TextureFormat::Rgba8Unorm
		&& std::env::var_os("RAC_WGSL_DIR").is_none()
		&& let Some(source) = rewrite(&text)
	{
		return (source, FORMAT);
	}
	(text, GEO_FORMAT)
}

fn rewrite(src: &str) -> Option<String> {
	let gather = body(src, "@fragment fn fs_gi_p(v: VO)")?;
	let taps = if gather.contains("let ns3 = textureLoad(ao_in, clamp(qs3,") { 4 } else { 1 };
	let read = swap(gather, "nr.yzw", "c7_normal(nr.y, q)", 1)?;
	let read = swap(&read, "ns.yzw", "c7_normal(ns.y, qs)", taps)?;
	let geo = swap(GEO_WGSL, "@location(0) vec4<f32>", "@location(0) vec2<f32>", 1)?;
	let geo = swap(&geo, "vec4<f32>(-1.0, 0.0, 0.0, 0.0)", "vec2<f32>(-1.0, 0.0)", 1)?;
	let geo = swap(&geo, "vec4<f32>(textureLoad(lin, h, 0).r, nr.xyz)",
		"vec2<f32>(textureLoad(lin, h, 0).r, c7_store(nr))", 1)?;
	let geo = geo.replace("yzw = the cell's normal as fs_gi loads it.", "y = packed RGB8 and exact decode corrections.");
	let source = swap(src, gather, &read, 1)?;
	swap(&source, GEO_WGSL, &format!("{}\n{geo}", include_str!("packed.wgsl")), 1)
}
