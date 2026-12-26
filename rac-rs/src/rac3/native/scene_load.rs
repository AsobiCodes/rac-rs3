//! Assemble a complete GPU scene on the loader, off the window and game
//! threads. SceneCtx only owns device resources. The surface and the live
//! scene stay with the host until an entire replacement is available.
use crate::world::World;
use rac_engine::viewer::{Gpu,Scene,gpu::SceneCtx};
use std::collections::HashMap;
use std::time::Instant;

pub(crate) struct Ready {
	pub world: World,
	pub streamed: bool,
	gpu: Prepared,
	materials: (bool, bool),
	/// Test server only (serve/kept.rs).
	key: Option<crate::serve::kept::Key>,
}

enum Prepared {
	Cold,
	/// Test server only: the scene in the renderer holds just this.
	Same,
	Built(Option<Scene>, Option<rac_engine::viewer::gpu::ReadyStudio>),
}

fn build(ctx: &SceneCtx, w: &mut World) -> Option<Scene> {
	ctx.studio_level.set(w.level);
	rac_engine::texpack::prepared::adopt(w.repl.take());
	if rac_engine::texcensus::on() { crate::tex_census::world(w); }
	let layers = rac_engine::viewer::gpu::p5::stage(ctx,w.level,w.chunk,&mut w.terrain,&mut w.shrubs,&mut w.ties,&w.textures);
	let mut scene = ctx.build_scene(&w.terrain, &w.shrubs, &w.ties, &w.textures, w.sky.as_ref(),
		None, None, usize::MAX, |_| Some(Vec::new()), &HashMap::new(), &HashMap::new(),
		w.occ.clone() /* [b73 S] ties no camera cell shows (R3-SPHERE) */, Vec::new(), 0.0, &[], &[], &[]);
	if let Some(s) = &mut scene { s.boards = rac_engine::viewer::gpu::layer_fx::boards::Boards::new(&w.textures, &w.boards); }
	if let Some(s) = &mut scene { s.mist = crate::faded_feet::field(w.level, &w.feet, w.coll.as_deref()); }
	if let Some((layers, restore)) = layers {
		restore.restore(&mut w.terrain,&mut w.shrubs,&mut w.ties);
		if let Some(s) = &mut scene { s.p5 = Some(layers); }
	}
	scene
}

// The scene keeps all terrain. Only the planner needs these CPU faces
// after build_scene, so filter in place as soon as the GPU copy exists.
fn prepare_plants(w: &mut World) {
	if w.coll.is_some() && crate::veg::grows(w.level) {
		w.terrain = crate::veg::without_goo(std::mem::take(&mut w.terrain), &w.textures, w.level);
	}
}

impl Ready {
	/// `still`: is this level still asked for (another load may have come meanwhile)?
	pub(super) fn prepare(mut world: World, ctx: Option<&mut SceneCtx>, streamed: bool, still: impl Fn() -> bool) -> Self {
		// Hash the original decoded pixels off the window thread. Publishing
		// must wait until install, since another travel can cancel this job.
		let t = Instant::now();
		let materials = crate::opt_rows_dead::facts_of(world.textures.values());
		eprintln!("rac3: native: level {} material scan on loader {:.2} ms", world.level, t.elapsed().as_secs_f64()*1000.);
		let key = crate::serve::kept::key(&world);
		// [062 TRAVEL] The light data begun on the way is for this very map, or it goes before anything is made for this one.
		let ahead = !streamed && rac_engine::viewer::gpu::studio_ahead::keep(world.level, world.chunk);
		if !streamed { super::flight::landed(world.level, world.chunk); }
		if ahead && ctx.is_none() { rac_engine::viewer::gpu::studio_ahead::clear(); }
		let gpu = match ctx {
			Some(_) if !streamed && crate::serve::kept::same(key.as_ref()) => {
				prepare_plants(&mut world);
				Prepared::Same
			}
			Some(ctx) => {
				let t = Instant::now();
				ctx.paced = streamed;
				if streamed { rac_engine::viewer::gpu::pace_texture_uploads(); }
				// [P88 LOADING] Not for a terrain chunk streamed in play: its light data stays, nobody would take the 2 GB.
				if !streamed && !ahead { rac_engine::viewer::studio::read_ahead(&ctx.device, world.level, world.chunk); }
				let scene = build(ctx,&mut world);
				// [P89] The light data here too, not on the window's thread.
				crate::memory_note::want();
				let wanted = streamed || still();
				if !wanted { rac_engine::viewer::studio::read_left(world.level); rac_engine::viewer::gpu::studio_ahead::clear(); }
				let studio = if streamed || !wanted { None } else { scene.as_ref().and_then(|s| ctx.prepare_studio(world.level, &world.textures, s)) };
				// Without a scene nobody took it.
				if ahead && studio.is_none() { rac_engine::viewer::gpu::studio_ahead::clear(); }
				eprintln!("rac3: native: level {} chunk {} scene built on loader in {:.1} ms",
					world.level,world.chunk,t.elapsed().as_secs_f64()*1000.);
				Prepared::Built(scene, studio)
			}
			// A quick load can finish decoding before the window owns a device.
			None => Prepared::Cold,
		};
		if matches!(gpu, Prepared::Built(..)) { prepare_plants(&mut world); }
		Self { world, streamed, gpu, materials, key }
	}

	pub(crate) fn install(mut self, g: &mut Gpu) -> World {
		crate::serve::kept::installed(self.key.take());
		let scene = match self.gpu {
			Prepared::Same => {
				crate::serve::kept::as_built(g, &self.world);
				crate::opt_rows_dead::note_world(self.world.level, self.materials);
				return self.world;
			}
			Prepared::Built(scene, studio) => {
				g.studio_ready = studio;
				scene
			}
			Prepared::Cold => {
				let scene = build(&g.ctx(), &mut self.world);
				prepare_plants(&mut self.world);
				scene
			}
		};
		if let Some(old) = std::mem::replace(&mut g.scene,scene) {
			// GPU buffers and thousands of CPU mesh allocations can keep the
			// event loop busy even after the swap. They are no longer shared.
			let _ = std::thread::Builder::new().name("rac3-retire".into()).spawn(move ||drop(old));
		}
		crate::opt_rows_dead::note_world(self.world.level, self.materials);
		self.world
	}
}

/// Decoding the initial quicksave can beat device creation. Sleep on the
/// loader until the window publishes an upload context. The condvar drops the
/// state lock while waiting. Streaming, F1 and a superseded load never wait.
/// If the window is unusually slow, preserve the old cold-install fallback.
pub(super) fn take_context(sh: &crate::shared::Shared, key: (u32,u32), initial: bool) -> Result<Option<SceneCtx>, ()> {
	use std::{sync::atomic::Ordering, time::Duration};
	let start = Instant::now();
	let mut state = sh.native.lock().map_err(|_| ())?;
	loop {
		if !wanted(state.resident, key) || sh.quit.load(Ordering::Relaxed) { return Err(()); }
		if state.scene_ctx.is_some() || !initial || state.renderer.open()
			|| super::first_upload::cancelled(sh) || start.elapsed() >= Duration::from_secs(5) {
			return Ok(state.scene_ctx.take());
		}
		state = sh.scene_ready.wait_timeout(state, Duration::from_millis(100)).map_err(|_| ())?.0;
	}
}

/// A different level or a new resident core invalidates an in-flight job.
/// Chunk movement within a core is coalesced by Tracker after publication.
pub(super) fn wanted(resident: Option<(u32,u32)>, ready: (u32,u32)) -> bool {
	resident == Some(ready)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_the_current_core_can_publish() {
		assert!(wanted(Some((9,0x935000)),(9,0x935000)));
		assert!(!wanted(Some((8,0x935000)),(9,0x935000)));
		assert!(!wanted(Some((9,0x8c0000)),(9,0x935000)));
		assert!(!wanted(None,(9,0x935000)));
	}

	#[test]
	fn travelling_back_during_decode_leaves_a_fresh_request_due() {
		use super::super::{NativeState,Tracker};
		let mut state = NativeState::default();
		let mut tracker = Tracker::new("");
		let x = (9,0x935000);
		state.world_ok = true;
		state.resident = Some(x);
		tracker.tried = Some(x);
		tracker.asked = Some(2);
		tracker.invalidate(&mut state);
		assert!(!state.world_ok);
		assert!(!wanted(state.resident,x));
		assert!(tracker.tried.is_none());
		assert!(tracker.asked.is_none());
	}
}
