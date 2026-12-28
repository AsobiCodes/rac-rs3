//! Native world layers (the ship's canopy glass, lamp / nanotech / bolt glows) drawn natively (round 3 batch 4). The pack unprojects
//! the triangles the GS captured (`gsfull/layer_tris.rs`) into world space; they go into the particle pass's vertex lists
//! (`part_verts`, one degenerate quad per triangle) under texture keys of their own, so they are drawn at the window's resolution,
//! at the smoothed camera, depth-tested against the world, with the blend the game used. Game-neutral; only a pack that calls
//! `set_layer_tris` has any (R&C1 never does).
mod transfer;
mod inputs;
pub(in crate::viewer) use inputs::LightInput;
pub mod beam;
pub mod boards;
pub mod motion;
pub mod projection;
pub mod stream;

use super::*;
use std::sync::Arc;

/// Ordered packet layers have their own run range, after the retail pool.
/// Their lighting is already gathered by LayerFx::lit. Keep it out of the
/// pool's second light collection, even for an effect later in the stream.
pub(in crate::viewer) const ORDERED_LAYER: u32 = 1 << 31;

#[derive(Default)]
struct PacketOrder {
	last: Option<(bool, u32)>,
	run: u32,
}

impl PacketOrder {
	fn next(&mut self, additive: bool, key: u32) -> u32 {
		// Only adjacent additive runs commute. In particular A over B
		// followed by sparks followed by A must keep the second A separate.
		let group = (additive, if additive { 0 } else { key });
		if self.last != Some(group) {
			self.run += 1;
			self.last = Some(group);
		}
		ORDERED_LAYER | self.run
	}
}

/// First `fx_tex` / `part_verts` texture key of the layer textures; `SLOTS` keys follow.
pub const LAYER_KEY: u32 = 0x3000_0000;
/// One slot per distinct texture a field may hand out (`layer_tris::MAX_TEX`) plus the blank one of the untextured prims, so no
/// triangle the GS removed from the overlay is ever skipped here.
const SLOTS: usize = crate::gsfull::layer_tris::MAX_TEX + 1;
/// Added to a layer key for the triangles drawn WITHOUT the depth test (an effect prim whose GS TEST has ZTST ALWAYS / ZTE off).
pub const NODEPTH: u32 = 0x100;
/// Added to a layer key for the replace-blend triangles (`WorldTri::replace`, GS ALPHA 0x88: Cs * As, no destination term); with
/// `ZWRITE` they write depth. Drawn in the level pass (`pass_layer_replace`), not in the particle pass.
pub const REPLACE: u32 = 0x200;
pub const ZWRITE: u32 = 0x400;
/// Added to a replace key whose pixels failing the GS alpha test take a second draw (`AlphaTest::sides`): their colour without depth
/// (`FAIL_RGB`: AFAIL FB_ONLY / RGB_ONLY) or their depth alone (`FAIL_Z`: ZB_ONLY).
pub const FAIL_RGB: u32 = 0x800;
pub const FAIL_Z: u32 = 0x1000;
/// The layer keys: `LAYER_KEY` + slot | the flags.
const BEFORE_HAZE: u32 = 0x2000;
const LAYER_KEYS: std::ops::Range<u32> = LAYER_KEY..LAYER_KEY + 2 * BEFORE_HAZE;

pub fn early(key: u32) -> bool {
	LAYER_KEYS.contains(&key) && key & (REPLACE | BEFORE_HAZE) != 0
}

/// Is this `part_verts` key a layer run drawn without the depth test?
pub fn no_depth(key: u32) -> bool {
	LAYER_KEYS.contains(&key) && key & NODEPTH != 0
}

/// A replace-blend layer run (`REPLACE`): Some(writes depth), None for every other key.
pub fn replace(key: u32) -> Option<bool> {
	(LAYER_KEYS.contains(&key) && key & REPLACE != 0).then_some(key & ZWRITE != 0)
}

/// The second draw of a replace run (the pixels failing the alpha test): Some(depth alone) / Some(false) = colour without depth.
pub fn fail_side(key: u32) -> Option<bool> {
	(replace(key).is_some() && key & (FAIL_RGB | FAIL_Z) != 0).then_some(key & FAIL_Z != 0)
}

/// The `fx_tex` key of a `part_verts` key: a layer key without its flags, any other key as it is.
pub fn tex_key(key: u32) -> usize {
	if LAYER_KEYS.contains(&key) { (key & !(NODEPTH | REPLACE | ZWRITE | FAIL_RGB | FAIL_Z | BEFORE_HAZE)) as usize } else { key as usize }
}

/// The `part_verts` key flags of a layer triangle.
fn flags(t: &WorldTri) -> u32 {
	let depth = if t.depth { 0 } else { NODEPTH };
	if !t.replace {
		return depth;
	}
	let fail = match t.alpha.sides(t.zwrite).1 {
		Some((true, _)) => FAIL_RGB,
		Some((false, _)) => FAIL_Z,
		None => 0,
	};
	depth | REPLACE | if t.zwrite { ZWRITE } else { 0 } | fail
}

/// One triangle in world space: positions, texture coordinates, colours (1.0 = the game's 128), the texture (`id` = its texel hash) and
/// the blend.
pub struct WorldTri {
	pub pos: [[f32; 3]; 3],
	pub uv: [[f32; 2]; 3],
	pub col: [[f32; 4]; 3],
	pub id: u64,
	pub tex: Arc<Texture>,
	pub additive: bool,
	/// Depth-tested against the world (false: drawn over it, the prim's GS TEST had no depth test).
	pub depth: bool,
	/// From an effect-program record (VU1 program 2: sparks, fire, explosions; `LayerTri.world` Some), not a GS world layer (lamp /
	/// bolt glows): only these light the scene with Particles Enhanced (`LayerFx::lit`), as R&C1 keeps its fixed glows out.
	pub effect: bool,
	/// The GS fog byte per corner (255 = none) of an ordinary blended layer: such a layer is a surface of the scene, the shader brings
	/// it into the scene's air (`layer_haze`, part_soft.wgsl). All others carry their fog in `col`.
	pub fog: [f32; 3],
	/// GS ALPHA (Cs - 0) * As + 0 (`layer_tris::LayerTri::replace`): Cs * As replaces the picture (`additive` is false).
	pub replace: bool,
	/// With `replace`: writes depth (the prim's ZBUF has ZMSK off).
	pub zwrite: bool,
	/// With `replace`: the prim's GS alpha test (which pixels write colour / depth); ALWAYS otherwise.
	pub alpha: crate::gsfull::layer_tris::AlphaTest,
}

impl WorldTri {
	/// A blended piece of the scene (glass, leaves, stones), not a glow, an effect sprite or a sheet that replaces the picture.
	pub fn surface(&self) -> bool {
		!self.additive && !self.effect && !self.replace && self.depth
	}
}

/// The textures held for the layers: texel hash -> (slot, the call that last used it).
#[derive(Default)]
pub struct LayerFx {
	slots: HashMap<u64, (u32, u64)>,
	tick: u64,
	/// [PC] Particles Enhanced: the additive effect-record triangles of the last call, per layer key (one degenerate quad each), for
	/// the effect lights (draw/passes.rs `pass_fx_lights`; their `part_verts` runs are run 0, which R&C1's lights skip).
	lit: BTreeMap<u32, Vec<Vertex>>,
	/// Alternative snapshot of the same ordered layers. A layer call
	/// chooses one representation for its entire lifetime.
	compact: bool,
	inputs: BTreeMap<u32, Vec<LightInput>>,
	/// Per layer key: its texture's mean alpha-weighted colour (partfx.rs `tint_of`), set on upload.
	tints: HashMap<u32, [f32; 3]>,
	/// Optional visual category, assigned on upload and replaced on slot reuse.
	plates: HashMap<u32, u8>,
	/// [PC] Fire / Smoke for a pack whose pool sprites are layer quads (R&C2, rac2/host/ov_fire.rs; empty for R&C1 = no effect): the
	/// quad each sprite of the next `set_particles` draws as (parallel to its sprite list), taken by that call.
	pool_quads: Vec<PoolQuad>,
	/// Per sprite of the last `set_particles` that had `pool_quads`: taken over by the smoke volumes or the fire (`Gpu::pool_taken`).
	taken: Vec<bool>,
	/// [b73 N, = R&C2 b134 WS] Slots handed out by `Gpu::layer_key` since the last layer call: the pool sprites drawn with them (and
	/// the quads the smoke volumes / the fire / the weapon kit hold under their keys and give back at draw time) are drawn AFTER that
	/// call, so it must not hand their slot to another texture (`pin`).
	handed: Vec<u32>,
}

/// [PC] A pool sprite's own quad (`Gpu::set_pool_quads`): corners in quad order (two triangles 0 1 2 and 0 2 3), uv, colour (1.0 = 128).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoolQuad {
	pub pos: [[f32; 3]; 4],
	pub uv: [[f32; 2]; 4],
	pub col: [[f32; 4]; 4],
}

impl PoolQuad {
	pub(super) fn verts(&self) -> [Vertex; 4] {
		std::array::from_fn(|k| Vertex { pos: self.pos[k], uv: self.uv[k], normal: [0.0; 3], colour: self.col[k], light: [0.0; 4] })
	}
}

impl LayerFx {
	/// Layer lights have the same lifetime as their geometry. An empty field
	/// retires both, even if the particle pool was not rebuilt on this frame.
	fn begin_layers(&mut self, runs: &mut BTreeMap<(u32, bool, u32), Vec<Vertex>>, tris: &[WorldTri]) {
		// A pool sprite may use the same layer texture as its captured
		// triangle. Remove those temporary copies before placing the layers.
		runs.retain(|(_, _, k), _| !LAYER_KEYS.contains(k));
		self.lit.clear();
		self.inputs.clear();
		if !tris.is_empty() {
			self.compact = crate::devtune::f32("light_inputs", 0.) > 0.5;
			self.tick += 1;
		}
		self.pin();
	}

	/// [b73 N, = R&C2 b134 WS] A new layer call: the slots handed out to pool sprites since the last call count as used in it, so
	/// `slot` never recycles one for a new texture. A pool sprite taken over by the smoke volumes / the fire / the weapon kit leaves
	/// the layer list (R&C2 `ov_fire.rs`, R&C3 `fx_smoke.rs Batch::finish`), so its texture looked least recently used; a new texture
	/// of the same call (e.g. the blank one of the untextured prims) was uploaded into its slot and the quad given back at draw time
	/// drew as a blank WHITE SQUARE in the sprite's colour. The sprites' textures are textures of the same field, so the pinned slots
	/// and the call's own fit in `SLOTS`.
	fn pin(&mut self) {
		if self.handed.is_empty() { return; }
		if transfer::use_bit(1) {
			let mut mask = [false; SLOTS];
			for i in self.handed.drain(..) { mask[i as usize] = true; }
			for (i, tick) in self.slots.values_mut() {
				if mask[*i as usize] { *tick = self.tick; }
			}
			return;
		}
		let (tick, handed) = (self.tick, std::mem::take(&mut self.handed));
		for e in self.slots.values_mut().filter(|e| handed.contains(&e.0)) {
			e.1 = tick;
		}
	}

	fn push_layer(&mut self, runs: &mut BTreeMap<(u32, bool, u32), Vec<Vertex>>, run: u32, key: u32, t: &WorldTri) {
		// A replace triangle's normal x carries its alpha test for the shader (viewer/layer_replace.wgsl vs_layer).
		let word = if t.replace { t.alpha.first_draw(t.zwrite).word() as f32 } else { 0.0 };
		let mark = self.plates.get(&(key & !BEFORE_HAZE)).copied().unwrap_or(0);
		let (light,chart)=crate::viewer::studio::action::plate(t,mark);
		let v = |i: usize| Vertex { pos: t.pos[i], uv: t.uv[i], normal: [word, chart[i][0], chart[i][1]], colour: t.col[i], light: if t.surface() { [t.fog[i], -1.0, 1.0, -5.0] } else { light } };
		let quad = [v(0), v(1), v(2), v(2)];
		runs.entry((run, t.additive, key | flags(t))).or_default().extend(quad);
		if t.effect && t.additive {
			let key = key & !BEFORE_HAZE;
			if self.compact {
				self.inputs.entry(key).or_default().push(LightInput::capture(&quad));
			} else {
				self.lit.entry(key).or_default().extend(quad);
			}
		}
	}

	/// The slot for a texture: its own, or a free one (the least recently used when all are taken, never one used this call).
	fn slot(&mut self, id: u64, held: impl Fn(u32) -> bool) -> Option<(u32, bool)> {
		if let Some(e) = self.slots.get_mut(&id) {
			e.1 = self.tick;
			return Some((e.0, !held(e.0)));
		}
		// Slots start at zero and eviction always replaces the evicted slot.
		let vacant = if transfer::use_bit(2) {
			(self.slots.len() < SLOTS).then_some(self.slots.len() as u32)
		} else {
			let used: Vec<u32> = self.slots.values().map(|e| e.0).collect();
			(0..SLOTS as u32).find(|s| !used.contains(s))
		};
		let free = vacant.or_else(|| {
			let (&old, &(s, at)) = self.slots.iter().min_by_key(|e| e.1.1)?;
			(at != self.tick).then(|| {
				self.slots.remove(&old);
				s
			})
		})?;
		self.slots.insert(id, (free, self.tick));
		Some((free, true))
	}

	/// The effect-record quads that light the scene (`lit`); empty unless a pack hands effect records (R&C1 never does).
	pub(in crate::viewer) fn lit(&self) -> &BTreeMap<u32, Vec<Vertex>> {
		&self.lit
	}

	pub(in crate::viewer) fn light_inputs(&self) -> &BTreeMap<u32, Vec<LightInput>> {
		&self.inputs
	}

	/// Start of `set_particles` over `n` sprites: the pack's quads for them (empty = draw the sprites as before) and a fresh taken list.
	pub(super) fn begin_pool(&mut self, n: usize) -> Vec<PoolQuad> {
		// set_particles has just cleared all runs, including the captured layers.
		self.lit.clear();
		self.inputs.clear();
		let q = std::mem::take(&mut self.pool_quads);
		self.taken.clear();
		self.taken.resize(if q.is_empty() { 0 } else { n }, false);
		q
	}

	/// `set_particles`: sprite `i` was taken over (smoke volume or fire); nothing unless the pack handed quads.
	pub(super) fn took(&mut self, i: usize) {
		if let Some(t) = self.taken.get_mut(i) {
			*t = true;
		}
	}

	/// Look up layer keys first, exactly as if they were inserted over the pool's keys.
	pub(in crate::viewer) fn tints_over<'a>(&'a self, base: &'a HashMap<u32, [f32; 3]>) -> impl Fn(u32) -> Option<[f32; 3]> + 'a {
		let merged = (!crate::viewer::partfx::walk()).then(|| {
			let mut t = base.clone();
			t.extend(self.tints.iter().map(|(k, v)| (*k, *v)));
			t
		});
		move |key| match &merged {
			Some(t) => t.get(&key).copied(),
			None => self.tints.get(&key).or_else(|| base.get(&key)).copied(),
		}
	}
}

impl Gpu {
	/// [PC] The `part_verts` texture key a texture (`WorldTri::id`) has after the last `set_layer_tris` (| `NODEPTH` when `depth` is
	/// false), None = not held. A pool sprite whose `tex` is `FX_TEX` + this key draws with that layer texture.
	/// [b73 N, = R&C2 b134 WS] The slot is kept for this texture through the next layer call (`LayerFx::pin`).
	pub fn layer_key(&mut self, id: u64, depth: bool) -> Option<u32> {
		let slot = self.layer_fx.slots.get(&id)?.0;
		let k = LAYER_KEY + slot;
		if !self.fx_tex.contains_key(&(k as usize)) {
			return None;
		}
		if !self.layer_fx.handed.contains(&slot) {
			self.layer_fx.handed.push(slot);
		}
		Some(if depth { k } else { k | NODEPTH })
	}

	/// [PC] The quads the sprites of the next `set_particles` call draw as (parallel to its sprite list; R&C2's effect quads). Never
	/// called by R&C1: its sprites draw as they always did.
	pub fn set_pool_quads(&mut self, quads: Vec<PoolQuad>) {
		self.layer_fx.pool_quads = quads;
	}

	/// [PC] Per sprite of the last `set_particles` that had pool quads: taken over by the smoke volumes or the fire (its quad comes back
	/// only on a frame where they do not draw). Empty after a call without pool quads.
	pub fn pool_taken(&self) -> &[bool] {
		&self.layer_fx.taken
	}

	/// [PC] R&C2's replace-blend layers (`REPLACE` keys; GS ALPHA 0x88, the level-14 lava sheet): drawn in the level pass after the
	/// world (terrain, ties: the lava is sent while the tie program is loaded [C: RAC2_OVLKIND prog 8]) and before the blended mobys,
	/// the shadow volumes and the particles, depth-tested, Cs * As over whatever is there. The prim's GS alpha test splits a run in two
	/// draws (`AlphaTest::sides`): the passing pixels write colour and, with `ZWRITE`, depth; then the failing ones what AFAIL lets
	/// through (`fail_side`). So the shadows fall on the sheet and what is behind it stays hidden, as on the GS. (Inside one run the
	/// failing pixels come after the passing ones, not in the GS's prim order.) R&C1 never has layer keys.
	pub(in crate::viewer) fn pass_layer_replace(&self, pass: &mut wgpu::RenderPass<'_>, warp: bool) {
		if warp { return; }
		let runs = self.part_verts.iter().filter(|((_, _, k), v)| early(*k) && !v.is_empty()).map(|((_, _, k), v)| (*k, v));
		let total = runs.clone().map(|(_, v)| v.len()).sum::<usize>();
		if total == 0 { return; }
		let vb = transfer::vertices(self, runs.clone().map(|(_, v)| v.as_slice()), total);
		let ib = crate::viewer::framebuf::quad_indices(&self.device, &self.queue, "replace layer indices", total as u32 / 4);
		pass.set_bind_group(0, &self.ubind, &[]);
		pass.set_vertex_buffer(0, vb.slice(..));
		pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
		let mut first = 0u32;
		for (key, v) in runs {
			let count = v.len() as u32 / 4 * 6;
			if key & BEFORE_HAZE != 0 {
				if let Some(tex) = self.fx_tex.get(&tex_key(key)) {
					pass.set_pipeline(&self.part_pipelines[1]); // additive, depth tested, no depth write
					pass.set_bind_group(1, tex, &[]);
					pass.draw_indexed(first..first + count, 0, 0..1);
				}
			} else if let (Some(tex), Some(zw)) = (self.fx_tex.get(&tex_key(key)), replace(key)) {
				pass.set_pipeline(&self.part_pipelines[super::part_pipes::REPLACE_PIPE + !zw as usize]);
				pass.set_bind_group(1, tex, &[]);
				pass.draw_indexed(first..first + count, 0, 0..1);
				if let Some(z) = fail_side(key) {
					pass.set_pipeline(&self.part_pipelines[super::part_pipes::REPLACE_PIPE + 2 + z as usize]);
					pass.draw_indexed(first..first + count, 0, 0..1);
				}
			}
			first += count;
		}
	}

	/// Replaces the layer triangles drawn this frame and the next ones (until the next call) by `tris`.
	pub fn set_layer_tris(&mut self, tris: &[WorldTri]) {
		self.layer_stream(tris, None);
	}

	/// Preserve the capture order when a pack mixes over and additive effects.
	pub fn set_ordered_layer_tris(&mut self, tris: &[WorldTri]) {
		self.layer_stream(tris, Some(PacketOrder::default()));
	}

	fn layer_stream(&mut self, tris: &[WorldTri], mut order: Option<PacketOrder>) {
		self.layer_fx.begin_layers(&mut self.part_verts, tris);
		crate::viewer::studio::action::sketch(tris, self.layer_fx.tick);
		let [x,y,z,clock]=self.studio_anchor;
		let b=&mut self.metalenv.studio;
		let anchor=[x,y,z];
		let eye=b.view.unwrap_or(anchor);
		let casts=b.lighting.begin(clock,b.level==Some(self.level) && b.family!=2 && !tris.is_empty());
		let fast_hits = transfer::use_bit(4);
		let mut previous = None;
		let field = crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed);
		let trace = crate::gsfull::gs::stream32(field);
		if trace { eprintln!("E32 stream f={field} tick={} input={}",self.layer_fx.tick,tris.len()); }
		for (i,t) in tris.iter().enumerate() {
			let fx_tex = &self.fx_tex;
			let (slot, upload) = match previous {
				Some((id, slot)) if fast_hits && id == t.id => (slot, false),
				_ => {
					let Some(pair) = self.layer_fx.slot(t.id, |s| fx_tex.contains_key(&((LAYER_KEY + s) as usize))) else { continue };
					previous = Some((t.id, pair.0));
					pair
				}
			};
			let key = LAYER_KEY + slot;
			if upload {
				let bind = self.upload_texture(Some(&t.tex));
				self.fx_tex.insert(key as usize, bind);
				if crate::viewer::studio::action::enabled() {
					self.layer_fx.plates.insert(key,crate::viewer::studio::action::classify(t));
				}
				self.layer_fx.tints.insert(key, crate::viewer::partfx::tint_of(&t.tex));
			}
			if casts {
				let mark=self.layer_fx.plates.get(&key).copied().unwrap_or(0);
				self.metalenv.studio.lighting.consider(t,mark);
			}
			let key = if t.additive && t.depth && !t.replace && (crate::looks::get().before_haze)(self.level, t) {
				key | BEFORE_HAZE
			} else { key };
			let run = order.as_mut().map_or(0, |o| o.next(t.additive, key | flags(t)));
			if trace { eprintln!("E32 stream f={field} tick={} i={i} run={run} early={} mark={} slot={slot} tex={:016x} xyz={:?} uv={:?} rgba={:?} fx={} add={} depth={} replace={} zw={}",
				self.layer_fx.tick,early(key | flags(t)),self.layer_fx.plates.get(&(LAYER_KEY + slot)).copied().unwrap_or(0),t.id,t.pos,t.uv,t.col,t.effect,t.additive,t.depth,t.replace,t.zwrite); }
			self.layer_fx.push_layer(&mut self.part_verts, run, key, t);
		}
		if casts {self.metalenv.studio.lighting.finish(eye,anchor,self.layer_fx.tick);}
	}

	/// The live camera supplies the facing plane after all native sprite
	/// positions are known. Additional quads are never fed back as lights.
	pub(in crate::viewer) fn studio_streaks(&mut self,eye:[f32;3],enabled:bool) {
		let b=&self.metalenv.studio;
		if b.level!=Some(self.level) || b.family==2 {return}
		let runs=&mut self.part_verts;
		runs.retain(|(run,_,key),_| *run!=u32::MAX || !LAYER_KEYS.contains(key));
		if !enabled {return}
		let Some(key)=self.layer_fx.plates.keys().filter(|&&key|self.fx_tex.contains_key(&(key as usize))).min().copied() else{return};
		let uv=[[0.,0.],[1.,0.],[1.,1.],[0.,1.]];
		b.lighting.streaks.cards(eye,|card|{
			let dst=runs.entry((u32::MAX,card.additive,key)).or_default();
			let [r,g,b]=card.rgb;
			for (pos,uv) in card.pos.into_iter().zip(uv){
				dst.push(Vertex{pos,uv,normal:[0.,uv[0],uv[1]],colour:[r,g,b,card.opacity],
					light:[card.mark as f32,card.size,card.phase,-17.]});
			}
		});
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::gsfull::layer_tris::AlphaTest;

	#[test]
	fn additive_runs_cannot_cross_over_layers() {
		let mut o = PacketOrder::default();
		let a = o.next(true, 23);
		assert_eq!(a, o.next(true, 45));
		let b = o.next(false, 23);
		assert!(b > a && a >= ORDERED_LAYER);
		assert_eq!(b, o.next(false, 23));
		let c = o.next(true, 23);
		assert!(c > b && o.next(false, 23) > c);
	}

	#[test]
	fn empty_layers_retire_lights_and_keep_other_particles() {
		let mut fx = LayerFx::default();
		let mut runs = BTreeMap::new();
		let tex = Arc::new(Texture { w: 1, h: 1, rgba: vec![[255; 4]] });
		let spark = WorldTri { fog: [255.0; 3],pos: [[0.; 3]; 3], uv: [[0.; 2]; 3], col: [[1.; 4]; 3], id: 1, tex, additive: true,
			depth: false, effect: true, replace: false, zwrite: false, alpha: AlphaTest::ALWAYS };
		fx.begin_layers(&mut runs, std::slice::from_ref(&spark));
		fx.push_layer(&mut runs, 0, LAYER_KEY, &spark);
		if fx.compact {
			assert_eq!(fx.light_inputs()[&LAYER_KEY].len(), 1);
		} else {
			assert_eq!(fx.lit()[&LAYER_KEY].len(), 4);
		}
		let other = (1, true, 7);
		runs.insert(other, runs[&(0, true, LAYER_KEY | NODEPTH)].clone());
		for _ in 0..2 {
			fx.begin_layers(&mut runs, &[]);
			assert!(fx.lit().is_empty() && fx.light_inputs().is_empty());
			assert_eq!(runs.len(), 1);
			assert_eq!(runs[&other].len(), 4);
		}
		// The other reset path clears all geometry before starting a new sprite pool.
		fx.begin_layers(&mut runs, std::slice::from_ref(&spark));
		fx.push_layer(&mut runs, 0, LAYER_KEY, &spark);
		runs.clear();
		let _ = fx.begin_pool(0);
		assert!(fx.lit().is_empty() && fx.light_inputs().is_empty());
		// A pool may reintroduce a layer key before the captured geometry is
		// handed back. Don't draw that sprite twice.
		runs.insert((1, true, LAYER_KEY), Vec::new());
		fx.begin_layers(&mut runs, std::slice::from_ref(&spark));
		fx.push_layer(&mut runs, 0, LAYER_KEY, &spark);
		assert_eq!(runs.len(), 1);
		assert!(runs.contains_key(&(0, true, LAYER_KEY | NODEPTH)));
	}

	#[test]
	fn a_texture_keeps_its_slot_and_a_full_store_recycles_the_oldest() {
		let mut f = LayerFx::default();
		f.tick = 1;
		assert_eq!(f.slot(7, |_| true), Some((0, true)), "first use uploads");
		assert_eq!(f.slot(7, |_| true), Some((0, false)), "second use reuses the bind group");
		assert_eq!(f.slot(7, |_| false), Some((0, true)), "a bind group the engine dropped is uploaded again");
		// Fill all slots in call 1, then call 2 recycles the least recently used one for a new texture.
		for id in 100..100 + SLOTS as u64 - 1 {
			assert!(f.slot(id, |_| true).is_some());
		}
		f.tick = 2;
		assert_eq!(f.slot(7, |_| true), Some((0, false)));
		let (s, up) = f.slot(999, |_| true).unwrap();
		assert!(up && s != 0, "slot {s}");
		// A call in which every slot is in use refuses a new texture instead of stealing one.
		let mut g = LayerFx::default();
		g.tick = 1;
		for id in 0..SLOTS as u64 {
			assert!(g.slot(id, |_| true).is_some());
		}
		assert_eq!(g.slot(500, |_| true), None);
	}

	#[test]
	fn every_texture_a_field_may_capture_has_a_slot() {
		// MAX_TEX distinct textures plus the blank one of the untextured prims: none of them is skipped (the GS already removed the prim).
		assert!(SLOTS > crate::gsfull::layer_tris::MAX_TEX);
		assert!(SLOTS as u32 <= NODEPTH, "slot numbers must not reach the NODEPTH flag");
		assert_eq!(tex_key(LAYER_KEY + 5 + NODEPTH), (LAYER_KEY + 5) as usize);
		assert_eq!(tex_key(LAYER_KEY + 5 + REPLACE + ZWRITE), (LAYER_KEY + 5) as usize);
		assert_eq!(tex_key(7), 7);
	}

	#[test]
	fn a_replace_layer_gets_its_own_key_flags() {
		let tex = Arc::new(Texture { w: 1, h: 1, rgba: vec![[255; 4]] });
		let t = |depth, replace, zwrite| WorldTri { fog: [255.0; 3],pos: [[0.0; 3]; 3], uv: [[0.0; 2]; 3], col: [[1.0; 4]; 3], id: 1, tex: tex.clone(), additive: false, depth, effect: false, replace, zwrite, alpha: AlphaTest::ALWAYS };
		assert_eq!(flags(&t(true, false, false)), 0, "over / additive layers keep their keys");
		assert_eq!(flags(&t(false, false, false)), NODEPTH);
		assert_eq!(flags(&t(true, true, true)), REPLACE | ZWRITE);
		assert_eq!(replace(LAYER_KEY + 3 + REPLACE + ZWRITE), Some(true));
		assert_eq!(replace(LAYER_KEY + 3 + REPLACE), Some(false));
		assert_eq!(replace(LAYER_KEY + 3), None);
		assert_eq!(replace(REPLACE | ZWRITE), None, "a pool texture key is never a layer");
		assert!(!no_depth(LAYER_KEY + 3 + REPLACE + ZWRITE));
	}

	#[test]
	fn a_replace_layer_s_alpha_test_picks_its_second_draw() {
		let tex = Arc::new(Texture { w: 1, h: 1, rgba: vec![[255; 4]] });
		let t = |zwrite, afail| WorldTri { fog: [255.0; 3],pos: [[0.0; 3]; 3], uv: [[0.0; 2]; 3], col: [[1.0; 4]; 3], id: 1, tex: tex.clone(), additive: false, depth: true, effect: false, replace: true, zwrite, alpha: AlphaTest { atst: 5, aref: 0x80, afail } };
		// The lava (TEST 0x5380b: GEQUAL 0x80, RGB_ONLY; ZMSK off): the failing pixels write their colour without depth.
		let lava = flags(&t(true, 3));
		assert_eq!(lava, REPLACE | ZWRITE | FAIL_RGB);
		assert_eq!((replace(LAYER_KEY + 2 + lava), fail_side(LAYER_KEY + 2 + lava)), (Some(true), Some(false)));
		assert_eq!(flags(&t(true, 1)), REPLACE | ZWRITE | FAIL_RGB, "FB_ONLY");
		assert_eq!(flags(&t(true, 2)), REPLACE | ZWRITE | FAIL_Z, "ZB_ONLY: depth alone");
		assert_eq!(fail_side(LAYER_KEY + 2 + flags(&t(true, 2))), Some(true));
		assert_eq!(flags(&t(true, 0)), REPLACE | ZWRITE, "KEEP: one draw, the failing pixels discarded");
		assert_eq!(flags(&t(false, 3)), REPLACE, "no depth writes: RGB_ONLY writes every pixel alike");
		assert_eq!(fail_side(LAYER_KEY + 2 + REPLACE + ZWRITE), None);
		assert_eq!(fail_side(LAYER_KEY + 2 + FAIL_RGB), None, "only a replace run has a second draw");
		// Every flag stays inside the layer keys and off the texture slot.
		let all = NODEPTH | REPLACE | ZWRITE | FAIL_RGB | FAIL_Z;
		assert!(LAYER_KEYS.contains(&(LAYER_KEY + SLOTS as u32 - 1 + all)));
		assert_eq!(tex_key(LAYER_KEY + 9 + all), (LAYER_KEY + 9) as usize);
		// The shader word of each draw: the lava keeps its test; RGB_ONLY without depth writes needs none.
		assert_eq!(t(true, 3).alpha.first_draw(true).word(), 5 | 0x80 << 3);
		assert_eq!(t(false, 3).alpha.first_draw(false), AlphaTest::ALWAYS);
	}
}
