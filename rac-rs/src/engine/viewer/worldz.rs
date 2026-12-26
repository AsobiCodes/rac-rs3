//! [PC] speed, build 118 C1 (no retail counterpart): an exact depth pre-pass of the Z-writing world (the world batch, the tfrag
//! batch's opaque texels, the opaque tie texels through tiez.rs), drawn before the world batch, so the expensive level-pass
//! fragments (`fs`, `fs_tfrag`, `fs_tie`: surface detail, sun PCF, metal, fire lookups) run about once per visible sample instead of
//! once per rasterised fragment.
//!
//! Order (all before the world batch; the main batches stay as they are):
//! 1. world Z: the world batch (+ the tfrag draws with a cull mode, which the main pass draws with `fs` too) with `fs_worldz` (the
//!    discards of `fs`, no colour), Z biased farther (`tiez::z_bias`), stencil untouched.
//! 2. tfrag mark: the tfrag draws without a cull mode, `fs_tfragz_mark`: the texels that blend AND write Z in `fs_tfrag`
//!    (alpha 0x60..0x7f) stencil their samples MARK (tested against the biased world Z: a superset of today's).
//! 3. ties: tiez.rs `pre_early` = its mark (blending Z-writing tie texels) and its Z pass (opaque tie texels, unmarked samples only).
//! 4. tfrag Z: `fs_tfragz_z` (alpha 0x80: `fs_tfrag` replaces the colour) writes its Z, biased, on the unmarked samples only.
//! The tie batch then restores the stencil (`tiez::draw_ties` with `owed`).
//!
//! Why the picture stays identical (per sample; every one of these batches tests LessEqual):
//! - Unmarked samples see only colour-replacing fragments from the world, tfrag and tie batches (`fs` blend None; tfrag / tie
//!   texels at alpha 0x80 under ALPHA_BLENDING: (Cs - Cd) x 1 + Cd = Cs, alpha As x 1 + Ad x 0 = 1; lower texels are discarded there
//!   and drawn by the no-Z passes after the ties). Their final colour is the last fragment at the minimum depth; the pre-filled
//!   minimum (biased farther) never rejects it, it writes its own exact Z, so the Z after the batches is today's too. A fragment
//!   within the bias behind it passes as today and is overwritten as today. Nothing between the world and the ties reads the colour
//!   of a sample whose only fragments replace it.
//! - Marked samples get only the world Z (and today's world batch replaces): from the tfrag batch on they draw as today.
//! - Same `vs` / `vs_tfrag` text: the pre-pass module is the plain level text + worldz.wgsl (the fire edits touch fragment code only).
//!   As tiez.rs: the remaining assumption is the same x / y / w per vertex between the two pipelines and a z within the bias; the
//!   fire module's quad sharing counts helper lanes only on NVIDIA Vulkan, so the same gate `tiez::backend_ok`.
//! Gate: RAC_WORLDZ ("0" off, "1" on, "ties" = step 3 only; unset: the pack's `world_z`: R&C2 AUTO, R&C1 off), the bindless
//! multi-draw path with tiez, no warp, no batch skipped. AUTO (build 120 W, worldz_auto.rs): on or off per scene by the measured GPU
//! time of the level pass with and without the pre-pass (the picture is the same either way); on while no GPU timestamps exist.
//!
//! "ties" mode (build 119 M, for R&C1: tfrag fragments hidden by LATER-drawn ties): only step 3, ahead of the world batch. Exact by the
//! same argument: the tie mark is depth-tested against the depth before the world batch, which every later Z write (LessEqual) only
//! brings nearer, so it marks a superset of the samples tiez's own pre-pass marks before the tie batch; on an unmarked sample the
//! biased tie Z rejects only world / tfrag fragments farther than the tie's opaque texel, whose colour that texel replaces (alpha 0x80)
//! and whose Z it overwrites with its own exact Z; a nearer one passes and writes its Z as today. The tie batch owes the restore.

use std::sync::{Mutex, OnceLock};

#[path = "worldz_auto.rs"]
mod auto;
#[cfg(feature="scene-winner")]
mod shell;
#[cfg(feature="scene-winner")]
pub(in crate::viewer) use shell::Shell;

/// The pre-pass entries, appended to the plain level text.
pub(super) const WGSL: &str = include_str!("worldz.wgsl");

/// The pre-pass module text: the plain level source with the entries after it (so `vs`, `vs_tfrag` are the same text).
fn text(main: &str) -> String {
	let mut out = main.to_string() + WGSL;
	if main.contains("fn st_prepare(") {
		// The studio colour path drops attachments before sampling. Its Z path
		// must reject those same fragments before they can hide an earlier layer.
		let start = out.find("@fragment fn fs_worldz(").unwrap();
		let at = start + out[start..].find("var c = world_texel(i);").unwrap();
		out.insert_str(at, "st_prepare(i);\n\t");
		out.push_str(include_str!("layers_depth.wgsl"));
	}
	out
}

/// What the pipelines are built from (gpu/setup.rs): the level pipeline layout (uniforms + one texture per draw) and source.
pub(super) struct Maker {
	pub device: wgpu::Device,
	pub layout: wgpu::PipelineLayout,
	pub src: String,
	pub format: wgpu::TextureFormat,
	pub depth_format: wgpu::TextureFormat,
}

/// One pre-pass pipeline's states (pinned by the tests).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct State {
	vs: &'static str,
	fs: &'static str,
	depth_write: bool,
	stencil_compare: wgpu::CompareFunction,
	stencil_pass: wgpu::StencilOperation,
	stencil_write_mask: u32,
	bias: i32,
}

/// World Z, tfrag mark, tfrag Z (`bias`: the tiez Z bias).
fn states(bias: i32) -> [State; 3] {
	use wgpu::{CompareFunction as C, StencilOperation as S};
	[
		State { vs: "vs", fs: "fs_worldz", depth_write: true, stencil_compare: C::Always, stencil_pass: S::Keep, stencil_write_mask: 0, bias },
		State { vs: "vs_tfrag", fs: "fs_tfragz_mark", depth_write: false, stencil_compare: C::Always, stencil_pass: S::Replace, stencil_write_mask: 0xff, bias: 0 },
		State { vs: "vs_tfrag", fs: "fs_tfragz_z", depth_write: true, stencil_compare: C::Equal, stencil_pass: S::Keep, stencil_write_mask: 0, bias },
	]
}

struct Pipes {
    height:Option<[wgpu::RenderPipeline;2]>,
    #[cfg(feature="scene-winner")]
    replay:Option<[wgpu::RenderPipeline;2]>,
    #[cfg(feature="scene-winner")]
    shells:Option<Shell>,
	layers: Option<wgpu::RenderPipeline>,
	/// World Z per cull mode (none, back, front: `Draw::cull`).
	world: [wgpu::RenderPipeline; 3],
	tmark: wgpu::RenderPipeline,
	tz: wgpu::RenderPipeline,
}

impl Maker {
	fn make(&self, module: &wgpu::ShaderModule, s: State, cull: Option<wgpu::Face>) -> wgpu::RenderPipeline {
		let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x3, 3 => Float32x4, 4 => Float32x4];
		let matrices = wgpu::vertex_attr_array![5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
		let vb = [
			Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<super::Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }),
			Some(wgpu::VertexBufferLayout { array_stride: 48, step_mode: wgpu::VertexStepMode::Instance, attributes: &matrices }),
			Some(wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![8 => Float32x4] }),
		];
		let face = wgpu::StencilFaceState { compare: s.stencil_compare, fail_op: wgpu::StencilOperation::Keep, depth_fail_op: wgpu::StencilOperation::Keep, pass_op: s.stencil_pass };
		let cache = super::pipewarm::cache();
		crate::viewer::registry::render(&self.device, &wgpu::RenderPipelineDescriptor {
			label: Some(if s.fs=="fs_shell" {"rac.glass.2x2"}else{s.fs}),
			layout: Some(&self.layout),
			vertex: wgpu::VertexState { module, entry_point: Some(s.vs), compilation_options: Default::default(), buffers: &vb[..match s.vs {"vs_p5"=>3,"vs_shell_clear"=>0,_=>1}] },
			fragment: Some(wgpu::FragmentState {
				module,
				entry_point: Some(s.fs),
				compilation_options: Default::default(),
				targets: &[Some(wgpu::ColorTargetState { format: self.format, blend: None, write_mask: if matches!(s.fs,"fs"|"fs_shell") {wgpu::ColorWrites::ALL} else {wgpu::ColorWrites::empty()} })],
			}),
			primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
			depth_stencil: Some(wgpu::DepthStencilState {
				format: self.depth_format,
				depth_write_enabled: Some(s.depth_write),
				depth_compare: Some(match s.fs {
                    "fs_shell_clear"=>wgpu::CompareFunction::Always,
                    "fs_shell"=>wgpu::CompareFunction::Equal,
                    _=>crate::gs_state::ztest(),
                }),
				stencil: wgpu::StencilState { front: face, back: face, read_mask: 0xff, write_mask: s.stencil_write_mask },
				bias: wgpu::DepthBiasState { constant: s.bias, slope_scale: 0.0, clamp: 0.0 },
			}),
			multisample: wgpu::MultisampleState { count: super::targets::msaa(), ..Default::default() },
			multiview_mask: None,
			cache: cache.as_ref().map(|c| &c.cache),
		})
	}

	fn build(&self) -> Pipes {
        let source=text(&self.src);
        #[cfg(feature="scene-winner")]
        let replay=crate::viewer::gpu::coverage::enabled()
            && self.device.features().contains(wgpu::Features::SHADER_EARLY_DEPTH_TEST)
            && source.contains("fn fs_layers_z(") && source.contains("fn vs_p5(")
            && source.matches("@fragment fn fs(i: VOut)").count()==1;
        // This is the prepass module only. Its otherwise unused colour entry
        // now shades a replay after exact coverage and never writes depth.
        #[cfg(feature="scene-winner")]
        let source=if replay{source.replacen("@fragment fn fs(i: VOut)",
            "@fragment @early_depth_test(force) fn fs(i: VOut)",1)}else{source};
        let source=if crate::devtune::f32("studio_layer_mask",0.)>0.5 {
            super::flitquad::coverage::adapt(source)
        }else{source};
        #[cfg(feature="scene-winner")]
        let (source,mode)={
            let mut s=source;
            let mode=shell::adapt(&mut s,replay);
            (s,mode)
        };
        let code=if std::env::var_os("RAC_WGSL_DIR").is_some(){
            crate::devtune::wgsl("level worldz",source.into())
        }else{source.into()};
        let module=crate::viewer::registry::shader(&self.device,wgpu::ShaderModuleDescriptor{
            label:Some("level worldz"),source:wgpu::ShaderSource::Wgsl(code)});
		let [w, m, z] = states(super::tiez::z_bias());
		let culls = [None, Some(wgpu::Face::Back), Some(wgpu::Face::Front)];
		let layers = (self.src.contains("fn st_prepare(") && self.src.contains("fn vs_p5(")).then(|| {
			self.make(&module, State { vs: "vs_p5", fs: "fs_layers_z", ..w }, None)
		});
        // Identical vertex module, layout, depth test and sample count.
        // Leave the biased tie prepass and all blended draws unmodified.
        #[cfg(feature="scene-winner")]
        let replay=replay.then(||{
            let state=State {vs:"vs_p5",fs:"fs_layers_z",bias:0,..w};
            let z=self.make(&module,state,None);
            let colour=self.make(&module,State {fs:"fs",depth_write:false,..state},None);
            eprintln!("worldz: early layer colour with exact coverage");
            [z,colour]
        });
        let height=self.src.contains("fn height_world(").then(||{
            let [base,_,_]=states(0);
            [
             self.make(&module,State{fs:"height_world",..base},None),
             self.make(&module,State{fs:"height_terrain",vs:"vs_tfrag",..base},None)
            ]
        });
        Pipes {
            height,
            #[cfg(feature="scene-winner")]
            replay,
            #[cfg(feature="scene-winner")]
            shells:(mode>0).then(||Shell::new(self,&module,w,mode)),
            layers, world: culls.map(|c| self.make(&module, w, c)), tmark: self.make(&module, m, None), tz: self.make(&module, z, None) }
	}
}

/// The pre-pass: its maker and pipelines, built on the first frame that takes it inside the build guard (None = refused).
pub(crate) struct WorldZ {
	maker: Maker,
	set: OnceLock<Option<Pipes>>,
}

impl WorldZ {
	pub(super) fn new(maker: Maker) -> WorldZ {
		WorldZ { maker, set: OnceLock::new() }
	}

	fn pipes(&self) -> Option<&Pipes> {
		if super::pipe_guard::off(super::pipe_guard::Effect::WorldZ) {
			return None;
		}
		let d = &self.maker.device;
		self.set.get_or_init(|| {
			super::compile_progress::queued();
			let built = super::pipe_guard::guard(d, super::pipe_guard::Effect::WorldZ, || self.maker.build());
			super::compile_progress::completed();
			built
		}).as_ref()
	}
}

/// The pre-pass modes (`on`): none, the whole pre-pass (steps 1..4), the tie steps only ("ties early": step 3 before the world batch).
const OFF: u8 = 0;
const FULL: u8 = 1;
const TIES: u8 = 2;
/// The whole pre-pass or none, chosen per scene by GPU time (worldz_auto.rs).
const AUTO: u8 = 3;

/// RAC_WORLDZ: "0" off, "1" the whole pre-pass, "ties" only the tie mark + Z (step 3) ahead of the world batch, else the pack's
/// `world_z` (true = AUTO: the whole pre-pass or none by measured GPU time).
fn on() -> u8 {
	static M: OnceLock<u8> = OnceLock::new();
	*M.get_or_init(|| parse(std::env::var("RAC_WORLDZ").ok().as_deref(), crate::pack::get().world_z))
}

fn parse(v: Option<&str>, dflt: bool) -> u8 {
	match v {
		Some("0") => OFF,
		Some("1") => FULL,
		Some("ties") => TIES,
		_ if dflt => AUTO,
		_ => OFF,
	}
}

/// passtime.rs `features`: the pass timer runs for AUTO.
pub(super) fn auto_timer() -> bool {
	on() == AUTO
}

/// The scene key of AUTO: the world and tfrag vertex buffer sizes (new at a level load; ties and textures can change in play).
fn scene_key(scene: &super::Scene) -> u64 {
	scene.world.vbuf.size() ^ scene.tfrags.vbuf.size().rotate_left(29)
}

/// AUTO: whether this frame draws the whole pre-pass (worldz_auto.rs); on (today's default) while the timer has no readings. One
/// chooser step per frame (split view's Classic half never calls passtime frame_begin / frame_end: it reuses the previous answer, so during a probe the two halves of one displayed frame can draw different modes); the answer is noted for the frame in
/// passtime.rs (`note_mode`, so its reading counts for that mode). One `worldz auto:` line per decision under RAC_DIAG.
fn auto_full(scene: &super::Scene) -> bool {
	// (chooser, (frame, answer) of the last step)
	static CHOOSER: Mutex<Option<(auto::Auto, Option<(u64, bool)>)>> = Mutex::new(None);
	static T0: OnceLock<std::time::Instant> = OnceLock::new();
	let Some((frame, by)) = super::passtime::level_reading() else { return true };
	let now = T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64();
	let mut c = CHOOSER.lock().unwrap_or_else(|e| e.into_inner());
	let (chooser, last) = c.get_or_insert_with(|| (auto::Auto::default(), None));
	let full = match *last {
		Some((f, full)) if f == frame => full,
		_ => {
			let (full, d) = chooser.step(now, auto::Reading { by }, scene_key(scene));
			if let Some(d) = d.filter(|_| crate::diag::on()) {
				eprintln!("{}", d.line());
			}
			*last = Some((frame, full));
			full
		}
	};
	super::passtime::note_mode(full);
	full
}

/// Draws one batch's list with `pick(cull) -> Some(pipeline)` (None: the draw is not part of this step).
fn draw_list<'a>(pass: &mut wgpu::RenderPass<'_>, scene: &super::Scene, batch: &super::Batch, pick: impl Fn(u8) -> Option<&'a wgpu::RenderPipeline>) {
	pass.set_vertex_buffer(0, batch.vbuf.slice(..));
	pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
	let mut last: Option<*const wgpu::RenderPipeline> = None;
	let mut texture = None;
	for d in &batch.draws {
		let Some(p) = pick(d.cull) else { continue };
		if last != Some(p as *const _) {
			pass.set_pipeline(p);
			last = Some(p as *const _);
		}
		if texture != Some(d.texture) {
			pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
			texture = Some(d.texture);
		}
		pass.draw_indexed(d.start..d.start + d.count, 0, d.inst..d.inst + 1);
	}
}

fn world_depth(pass: &mut wgpu::RenderPass<'_>, scene: &super::Scene, p: &Pipes) {
	// 1. world Z (+ the tfrag draws the main pass draws with `fs`: those with a cull mode).
	draw_list(pass, scene, &scene.world, |c| Some(&p.world[c as usize]));
	draw_list(pass, scene, &scene.tfrags, |c| (c != 0).then(|| &p.world[c as usize]));
	super::passtime::lap(pass, "worldz world"); // [probe] RAC_GPU_PASSES lap (passtime.rs)
}

/// Depth for the source surfaces left in the fast frame. Do not schedule
/// a second world pass. The colour pass uses exactly the same material test.
#[cfg(feature="scene-winner")]
pub(super) fn surface_depth(bl:&super::bindless::Bindless)->Option<(&wgpu::RenderPipeline,Option<&wgpu::RenderPipeline>,Option<&Shell>)>{
    let p=bl.worldz.as_ref()?.pipes()?;
    if let Some([depth,shade])=&p.replay{return Some((depth,Some(shade),p.shells.as_ref()));}
    Some((p.layers.as_ref()?,None,None))
}

/// Opaque world and layers both replace colour. Move only the opaque world Z
/// ahead of the layer colour pass. The stencil and all blends stay in order.
/// AUTO measures the combined cost, including drawing the layer geometry twice.
pub(super) fn before_layers<'a>(pass: &mut wgpu::RenderPass<'_>, bl: &'a super::bindless::Bindless, scene: &super::Scene) -> Option<&'a wgpu::RenderPipeline> {
	let mode = on();
	if !matches!(mode, FULL | AUTO) { return None; }
	let p = bl.worldz.as_ref()?.pipes()?;
	let z = p.layers.as_ref()?;
	if !super::tiez::pre_ready(bl) || (mode == AUTO && !auto_full(scene)) { return None; }
	world_depth(pass, scene, p);
	Some(z)
}

/// Before the world batch (gpu/draw/pass_world.rs, `bi` 0): the whole pre-pass where it is wanted and built. `ties`: the tie list's
/// multi-draw runs, `tex_array`: the ties' bind group 1, `size`: the level pass's render target (the tie rule `tiez::wanted`).
/// True = drawn: the tie batch owes the stencil restore (`tiez::draw_ties`).
/// The caller sets every buffer, pipeline and bind group 1 again for its batches.
pub(super) fn early(pass: &mut wgpu::RenderPass<'_>, bl: &super::bindless::Bindless, scene: &super::Scene, ties: &super::bindless::Runs, tex_array: &wgpu::BindGroup, size: wgpu::Extent3d, world_written: bool) -> bool {
	let mode = on();
	if mode == OFF {
		return false;
	}
	if mode == TIES {
		// "ties early": only step 3, so the world and tfrag fragments behind an opaque tie texel fail early Z (exactness: module doc).
		// RV119 m1: only where the tie batch would take its own pre-pass (`tiez::wanted`, the same rule as `draw_ties`).
		if !super::tiez::wanted(super::metalpipe::fls_fire(), size.width * size.height) || !super::tiez::pre_ready(bl) {
			return false;
		}
		pass.set_vertex_buffer(0, scene.ties.vbuf.slice(..));
		pass.set_index_buffer(scene.ties.ibuf.slice(..), wgpu::IndexFormat::Uint32);
		pass.set_bind_group(1, tex_array, &[]);
		super::tiez::pre_early(pass, bl, ties);
		return true;
	}
	let Some(p) = bl.worldz.as_ref().and_then(|w| w.pipes()) else { return false };
	if !super::tiez::pre_ready(bl) {
		return false;
	}
	// RV120 m4: AUTO is stepped only where the pre-pass can draw (else both sides are the same path).
	if mode == AUTO && !auto_full(scene) {
		return false;
	}
	if !world_written { world_depth(pass, scene, p); }
	// 2. tfrag mark.
	pass.set_stencil_reference(super::tiez::MARK);
	draw_list(pass, scene, &scene.tfrags, |c| (c == 0).then_some(&p.tmark));
	super::passtime::lap(pass, "worldz tmark"); // [probe]
	// 3. ties: mark + Z (tiez.rs).
	pass.set_vertex_buffer(0, scene.ties.vbuf.slice(..));
	pass.set_index_buffer(scene.ties.ibuf.slice(..), wgpu::IndexFormat::Uint32);
	pass.set_bind_group(1, tex_array, &[]);
	super::tiez::pre_early(pass, bl, ties);
	// 4. tfrag Z on the unmarked samples (tiez leaves the reference at STENCIL_CLEAR; set it again for clarity).
	pass.set_stencil_reference(super::shadowvol::STENCIL_CLEAR);
	draw_list(pass, scene, &scene.tfrags, |c| (c == 0).then_some(&p.tz));
	super::passtime::lap(pass, "worldz tz"); // [probe]
	true
}

impl super::bindless::Bindless {
	/// gpu/setup.rs: the world pre-pass's maker next to the tie pre-pass (only where tiez exists: Vulkan + NVIDIA, multi-draw).
	pub(super) fn with_worldz(mut self, maker: impl FnOnce() -> Maker) -> Self {
		if self.tiez.is_some() {
			self.worldz = Some(WorldZ::new(maker()));
		}
		self
	}
}

#[cfg(test)]
#[path = "worldz_tests.rs"]
mod tests;

impl WorldZ { pub(super) fn boot(&self) {let _=self.pipes();} }

/// Use the same array texture and sampler selection as the ordinary tie draw.
pub(super) fn height_array(m:&super::metalpipe::LevelMaker,src:&str)->Option<wgpu::RenderPipeline>{
    if !src.contains("fn height_world("){return None;}
    let maker=Maker{device:m.device.clone(),layout:m.layout.clone(),src:String::new(),
        format:m.format,depth_format:m.depth_format};
    Some(maker.make(&m.mods.plain,State{fs:"height_world",..states(0)[0]},None))
}

pub(super) fn height(bl:&super::bindless::Bindless)->Option<&[wgpu::RenderPipeline;2]>{
    bl.worldz.as_ref()?.pipes()?.height.as_ref()
}
