//! [b37 WX2] A pack's menu model: one mesh drawn at the end of the HUD pass, over the GS overlay picture (a retail menu's own 3D: the
//! R&C3 vendor / Weapons page weapon model), placed by the game's own model -> picture matrix. The pack gives the mesh
//! (`set_menu_model_mesh`) and, per frame, the matrix and light (`set_menu_model_draw`); it is drawn only while the retail overlay
//! quad is in the HUD (a modern page that hides the retail menu hides it too). Nothing is drawn until a pack sets it: R&C1 / R&C2
//! never call the setters, so their frames are unchanged.
use super::*;
use std::sync::Mutex;

/// [b70 M2] Ambient of the item-preview turntable (f32 bits). Default 0.62 = every game as before; the R&C3 pack raises it (item models
/// were too dark next to the game's own preview).
static ITEM_PREVIEW_AMBIENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f1e_b852);

/// Pack, before the first preview is built: the ambient light of item previews (clamped 0.2..1.5). Models already built keep theirs.
pub fn set_item_preview_ambient(a: f32) {
	ITEM_PREVIEW_AMBIENT.store(a.clamp(0.2, 1.5).to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// How the menu model is drawn this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuDraw {
	/// Model -> overlay picture (columns): x, y in picture units (0..1 over the overlay quad, y down) times w, depth (0 near .. 1 far) times w, w.
	pub to_pic: [[f32; 4]; 4],
	/// The light's colour (1.0 = GS 0x80), the direction to it in model axes, the ambient colour.
	pub light: [f32; 3],
	pub to_light: [f32; 3],
	pub ambient: [f32; 3],
}

struct Built {
	stamp: u64,
	batch: Batch,
	verts: Vec<Vertex>,
	ambient: [f32; 3],
}

static BUILT: Mutex<Option<Built>> = Mutex::new(None);
static DRAW: Mutex<Option<MenuDraw>> = Mutex::new(None);
/// The preview uniform slot this draw takes (0..5 and 7 are the R&C1 previews / item panel / bolts).
const SLOT: usize = 6;

/// The pack's menu model is gone (a new scene: its texture slots are other ones).
pub fn clear_menu_model() {
	if let Ok(mut b) = BUILT.lock() {
		*b = None;
	}
	if let Ok(mut d) = DRAW.lock() {
		*d = None;
	}
}

/// The generation of the mesh built (None = none).
pub fn menu_model_gen() -> Option<u64> {
	BUILT.lock().ok().and_then(|b| b.as_ref().map(|b| b.stamp))
}

impl Gpu {
	/// Add a lazily loaded item to the same turntable used by the static
	/// scene previews. The scene owns the buffers and releases them on unload.
	/// The caller supplies immutable texture keys unique within this scene.
	pub fn ensure_item_preview(&mut self, class: u16, load: impl FnOnce() -> Option<(Mesh, HashMap<u32, Texture>)>) -> bool {
		let id = u32::from(class);
		let Some(scene) = self.scene.as_ref() else { return false };
		if scene.previews.contains_key(&id) { return true; }
		let Some((mesh, textures)) = load() else { return false };
		if mesh.positions.is_empty() || mesh.faces.is_empty() { return false; }
		let mut keys: Vec<_> = mesh.faces.iter().map(|f| f.0 & crate::mobies::SLOT_MASK).collect();
		keys.sort_unstable();
		keys.dedup();
		self.add_texture_slots(&keys, &textures);
		let mut slots = self.scene.as_ref().unwrap().tex_slots.clone();
		let mut bind = Vec::new();
		let (batch, lo, hi, mut verts) = self.batch(&[&mesh], None, false, &textures, &mut bind, &mut slots);
		if !bind.is_empty() { return false; }
		let centre = [0, 1, 2].map(|i| (lo[i] + hi[i]) * 0.5);
		let radius = (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f32>().sqrt() * 0.5;
		if !radius.is_finite() || radius <= 0.0 { return false; }
		for v in &mut verts {
			v.colour[3] = 0.0;
			// The camera turns all the way around these items. Keep the unlit face readable.
			v.light = Gpu::pack_light([f32::from_bits(ITEM_PREVIEW_AMBIENT.load(std::sync::atomic::Ordering::Relaxed)); 3], MENU_LIGHT_SLOT, MENU_LIGHT_SLOT, 0.0);
		}
		self.queue.write_buffer(&batch.vbuf, 0, bytemuck::cast_slice(&verts));
		self.scene.as_mut().unwrap().previews.insert(id, (batch, centre, radius));
		true
	}

	/// Pack: the menu model's mesh, generation `stamp` (the same generation again is a no-op). Its texture keys must already have
	/// slots in the scene (`add_texture_slots`). False (nothing built) without a scene or with a key that has no slot.
	pub fn set_menu_model_mesh(&mut self, stamp: u64, mesh: &Mesh) -> bool {
		if menu_model_gen() == Some(stamp) {
			return true;
		}
		let Some(scene) = self.scene.as_mut() else { return false };
		let mut slots = std::mem::take(&mut scene.tex_slots);
		let mut bind = Vec::new();
		let (batch, _, _, verts) = self.batch(&[mesh], None, false, &HashMap::new(), &mut bind, &mut slots);
		let scene = self.scene.as_mut().unwrap();
		scene.tex_slots = slots;
		if !bind.is_empty() {
			return false; // a texture without a slot: `batch` made one the scene does not hold
		}
		if let Ok(mut b) = BUILT.lock() {
			*b = Some(Built { stamp, batch, verts, ambient: [-1.0; 3] });
		}
		true
	}

	/// Pack, each frame: the menu model's placement and light (None = not drawn).
	pub fn set_menu_model_draw(&mut self, d: Option<MenuDraw>) {
		let ambient = d.map(|d| d.ambient);
		if let (Ok(mut b), Some(a)) = (BUILT.lock(), ambient) {
			if let Some(b) = b.as_mut().filter(|b| b.ambient != a) {
				// The light word of every vertex: the ambient and the menu light slot (as the pause previews).
				for v in &mut b.verts {
					v.colour[3] = 0.0;
					v.light = Gpu::pack_light(a, MENU_LIGHT_SLOT, MENU_LIGHT_SLOT, 0.0);
				}
				self.queue.write_buffer(&b.batch.vbuf, 0, bytemuck::cast_slice(&b.verts));
				b.ambient = a;
			}
		}
		if let Ok(mut g) = DRAW.lock() {
			*g = d;
		}
	}

	/// End of the HUD pass: the menu model over the retail overlay picture, its own depth (cleared over the picture first).
	pub(super) fn pass_menu_model(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene, sw: f32, sh: f32) {
		let Some(d) = DRAW.lock().ok().and_then(|g| *g) else { return };
		let Ok(built) = BUILT.lock() else { return };
		let Some(b) = built.as_ref() else { return };
		if b.batch.draws.iter().any(|x| x.texture >= scene.bind_groups.len()) {
			return;
		}
		let Some(q) = self.hud.iter().find(|q| q.tex == RETAIL_OV_TEX && q.corners.is_none() && q.uv == [0.0, 0.0, 1.0, 1.0]) else { return };
		let r = q.rect;
		if r[2] < 2.0 || r[3] < 2.0 || sw < 2.0 || sh < 2.0 {
			return;
		}
		// Picture (u, v) -> window NDC.
		let (ax, ox) = (2.0 * r[2] / sw, 2.0 * r[0] / sw - 1.0);
		let (ay, oy) = (-2.0 * r[3] / sh, 1.0 - 2.0 * r[1] / sh);
		let vp = d.to_pic.map(|c| [ax * c[0] + ox * c[3], ay * c[1] + oy * c[3], c[2], c[3]]);
		let cam = Camera { pos: [0.0; 3], yaw: 0.0, pitch: 0.0, tan_half: 0.5, up: [0.0, 0.0, 1.0] };
		let mut pu = self.uniforms(&cam, &cam, sw / sh, (0.1, 100.0));
		pu.view_proj = vp;
		pu.fog = [0.0, 1.0e9, 255.0, 255.0];
		let (c, l) = (d.light, d.to_light);
		pu.lights[MENU_LIGHT_SLOT] = [[c[0], c[1], c[2], 0.0], [l[0], l[1], l[2], 0.0], [0.0; 4], [0.0; 4]];
		self.queue.write_buffer(&self.pbuf[SLOT], 0, bytemuck::bytes_of(&pu));
		// The overlay picture's area, clipped to the window: depth reset (far), then the model.
		let (x0, y0) = (r[0].max(0.0).floor(), r[1].max(0.0).floor());
		let (x1, y1) = ((r[0] + r[2]).min(sw).floor(), (r[1] + r[3]).min(sh).floor());
		if x1 <= x0 + 1.0 || y1 <= y0 + 1.0 {
			return;
		}
		let corner = |x: f32, y: f32| Vertex { pos: [x / sw * 2.0 - 1.0, 1.0 - y / sh * 2.0, 1.0], uv: [0.0, 0.0], normal: [0.0; 3], colour: [0.0; 4], light: [0.0; 4] };
		let quad = [corner(x0, y0), corner(x1, y0), corner(x1, y1), corner(x0, y1)];
		let vb = buffer(&self.device, "menu model clear vertices", bytemuck::cast_slice(&quad), wgpu::BufferUsages::VERTEX);
		let ib = buffer(&self.device, "menu model clear indices", bytemuck::cast_slice(&[0u32, 1, 2, 0, 2, 3]), wgpu::BufferUsages::INDEX);
		let [hx, hy, hw, hh] = self.upscale.hud_rect([x0, y0, x1 - x0, y1 - y0]);
		let [fx, fy, fw, fh] = self.upscale.hud_rect([0.0, 0.0, sw, sh]);
		pass.set_viewport(fx, fy, fw, fh, 0.0, 1.0);
		pass.set_scissor_rect(hx as u32, hy as u32, hw as u32, hh as u32);
		pass.set_pipeline(&self.clear_pipeline);
		pass.set_bind_group(0, &self.ubind, &[]);
		pass.set_bind_group(1, &self.hud_textures[0], &[]);
		pass.set_vertex_buffer(0, vb.slice(..));
		pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
		pass.draw_indexed(0..6, 0, 0..1);
		pass.set_pipeline(&self.pipeline);
		pass.set_bind_group(0, &self.pbind[SLOT], &[]);
		pass.set_vertex_buffer(0, b.batch.vbuf.slice(..));
		pass.set_index_buffer(b.batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
		for x in &b.batch.draws {
			pass.set_bind_group(1, &scene.bind_groups[x.texture], &[]);
			pass.draw_indexed(x.start..x.start + x.count, 0, 0..1);
		}
		for pipeline in self.moby_pipelines.iter() {
			pass.set_pipeline(pipeline);
			for x in &b.batch.draws {
				pass.set_bind_group(1, &scene.bind_groups[x.texture], &[]);
				pass.draw_indexed(x.start..x.start + x.count, 0, 0..1);
			}
		}
		pass.set_scissor_rect(fx as u32, fy as u32, fw as u32, fh as u32);
	}
}
