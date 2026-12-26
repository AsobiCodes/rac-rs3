//! The big weapon change: a baked clip moves the pieces of the weapon's own installed shape (`levelup/clip.rs` the file, `cut.rs` the
//! pieces, `pose.rs` the places, `gpu.rs` the drawing). A pack names the two models and hands over their shapes; the engine knows no game.
//! Window thread: `prepare` early (a thread does the work), `show` every picture, `dismiss`. No clip, a damaged one, another installed
//! shape or a refused shader: `state` says Failed and the pack plays its plain scene.
//! `fx.rs` = sparks and steam from the clip's events, `card.rs` = the card beside the weapon.
mod assembly;
mod card;
pub mod clip;
mod cut;
pub mod fit;
mod fx;
mod gpu;
mod hits;
mod inner;

/// Which trial of a picked film this is (the shader's `u.card.w`); 0 in the game.
pub static TRIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
mod pose;
mod thin;
mod wet;
mod whole;

pub use card::Text;
pub use gpu::Weapon;
use super::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// The two model numbers of a change; the third is 0, or the new level when the body stays and that level has a small scene of its own.
pub type Pair = (u16, u16, u8);

struct Ready {
	clip: clip::Clip,
	res: gpu::Res,
}

struct Slot {
	pair: Pair,
	made: Arc<OnceLock<Mutex<Option<Ready>>>>,
	sent: bool,
	/// Seconds of the clip on the screen; None = only prepared.
	t: Option<f32>,
	/// The card's words, until they are drawn.
	text: Option<Text>,
}

thread_local! { static SLOT: RefCell<Option<Slot>> = const { RefCell::new(None) }; }
/// The clip's sound for the thread that plays it, and its length.
type Sound = (Pair, [crate::audio::Clip; 2], f32);
static SOUND: Mutex<Option<Sound>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
	Nothing,
	Working,
	Ready,
	Failed,
}

/// `RAC_LEVELUP_DIR`, or `levelup` beside the exe (files newer than the game's data), or `data\levelup`.
fn folder() -> &'static PathBuf {
	static D: OnceLock<PathBuf> = OnceLock::new();
	D.get_or_init(|| std::env::var_os("RAC_LEVELUP_DIR").map(PathBuf::from).unwrap_or_else(|| {
		let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default();
		let own = exe.join("levelup");
		if own.join("levelup.mech").is_file() { own } else { exe.join("data").join("levelup") }
	}))
}

/// Is there a clip for this change? (Any thread; looks at the disk once per pair.)
pub fn exists(pair: Pair) -> bool {
	static SEEN: Mutex<Vec<(Pair, bool)>> = Mutex::new(Vec::new());
	let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
	if let Some(x) = s.iter().find(|x| x.0 == pair) {
		return x.1;
	}
	let there = crate::slim::size(folder().join(clip::Clip::name(pair))).is_ok();
	s.push((pair, there));
	there
}

/// The clip of this change: with a new body `FROM-TO.clip`; with the same one the small scene of the new level, the last one's for all
/// levels above it.
pub fn pick(from: u16, to: u16, level: u8) -> Option<Pair> {
	const LAST: u8 = 4;
	let small = [level, level.min(LAST)].map(|l| (from, to, l));
	let small = small.into_iter().filter(|_| from == to);
	small.chain([(from, to, 0)]).find(|&p| exists(p))
}

pub fn state(pair: Pair) -> State {
	SLOT.with_borrow(|s| match s {
		Some(s) if s.pair == pair => match s.made.get() {
			None => State::Working,
			Some(m) if m.lock().is_ok_and(|m| m.is_some()) => State::Ready,
			Some(_) => State::Failed,
		},
		_ => State::Nothing,
	})
}

fn sounds(c: &mut clip::Clip) -> Result<[crate::audio::Clip; 2], String> {
	let mut one = |k: usize| -> Result<crate::audio::Clip, String> {
		let (pcm, _) = rac_formats::sound::decode_adpcm(&std::mem::take(&mut c.sound[k])).map_err(|e| e.to_string())?;
		Ok(crate::audio::Clip { rate: c.rate, pcm: Arc::new(pcm), loop_start: None, reverb: false })
	};
	Ok([one(0)?, one(1)?])
}

fn make(d: &wgpu::Device, format: wgpu::TextureFormat, size: (u32, u32), pair: Pair, load: impl FnOnce(&clip::Clip) -> Option<[Weapon; 2]>) -> Result<Ready, String> {
	let t0 = Instant::now();
	let read = |name: &str| crate::slim::read(folder().join(name)).map_err(|e| format!("{name}: {e}"));
	let name = clip::Clip::name(pair);
	let file = read(&name)?;
	let mut c = clip::read(&file)?;
	c.same_weapon = pair.0 == pair.1 && pair.2 != 0;
	let known = read(&name.replace(".clip", ".thin")).ok().and_then(|b| thin::Thin::read(std::str::from_utf8(&b).ok()?, &file));
	// A precomputed list from a two-body exporter can retire the shared receiver
	// before the lock (Flux V2 and V3). In that case compute it with the current
	// scene semantics, keeping the visibility checks on all new pieces.
	let known = known.filter(|m| !c.same_weapon || !c.pieces.iter().zip(&m.show)
		.any(|(p, window)| p.side == 0 && *window != [0, u16::MAX]));
	c.root.soften_first();
	let parts = clip::read_mechanism(&read("levelup.mech")?)?;
	let sound = sounds(&mut c)?;
	let mut weapons = load(&c).ok_or("no model")?;
	(weapons[0].class, weapons[1].class) = (pair.0.into(), pair.1.into());
	for w in &mut weapons {
		super::liquid::prepare((w.class, 0), &w.mesh.positions, &w.mesh.uvs, &w.mesh.faces, &mut w.textures);
	}
	let t1 = Instant::now();
	let scopes = (d.push_error_scope(wgpu::ErrorFilter::Validation), d.push_error_scope(wgpu::ErrorFilter::Internal), d.push_error_scope(wgpu::ErrorFilter::OutOfMemory));
	let res = gpu::Res::new(d, format, size, &c, &parts, [&weapons[0], &weapons[1]], known);
	let wrong = [pollster::block_on(scopes.2.pop()), pollster::block_on(scopes.1.pop()), pollster::block_on(scopes.0.pop())];
	let mut res = res?;
	c.root.place[2].add(&std::mem::take(&mut res.rise));
	c.fit = res.fit.take();
	c.show = std::mem::take(&mut res.show);
	let t2 = Instant::now();
	res.sparks(&c);
	eprintln!("levelup: sparks made in {:.2} s", t2.elapsed().as_secs_f32());
	if let Some(e) = wrong.into_iter().flatten().next() {
		return Err(format!("the driver refuses it: {e}"));
	}
	eprintln!("levelup: {:04x} -> {:04x} ready: {:?}, files and models {:.2} s, cuts and shaders {:.2} s", pair.0, pair.1, res.count, (t1 - t0).as_secs_f32(), t1.elapsed().as_secs_f32());
	*SOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some((pair, sound, c.seconds()));
	Ok(Ready { clip: c, res })
}

/// The clip's sound (left, right) and its length in seconds, once it is ready.
pub fn sound(pair: Pair) -> Option<([crate::audio::Clip; 2], f32)> {
	SOUND.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|s| s.0 == pair).map(|s| (s.1.clone(), s.2))
}

pub fn seconds(pair: Pair) -> Option<f32> {
	SOUND.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|s| s.0 == pair).map(|s| s.2)
}

/// `t` seconds of the clip are on the screen from the next picture on.
pub fn show(pair: Pair, t: f32) {
	SLOT.with_borrow_mut(|s| {
		if let Some(s) = s.as_mut().filter(|s| s.pair == pair) {
			s.t = Some(t);
		}
	});
}

/// The words and numbers of the card beside the weapon.
pub fn card(pair: Pair, text: Text) {
	SLOT.with_borrow_mut(|s| {
		if let Some(s) = s.as_mut().filter(|s| s.pair == pair) {
			s.text = Some(text);
		}
	});
}

/// Back to the game; what was made is let go.
pub fn dismiss() {
	SLOT.with_borrow_mut(|s| {
		if s.as_ref().is_some_and(|s| s.t.is_some()) {
			*s = None;
		}
	});
}

/// The scene is the whole picture: nothing else is drawn, under it or over it.
pub(in crate::viewer) fn covering() -> bool {
	SLOT.with_borrow(|s| s.as_ref().is_some_and(|s| s.t.is_some()))
}

impl Gpu {
	/// Starts the work for this change unless it is done or under way. `load` runs on the new thread.
	pub fn levelup_prepare(&mut self, pair: Pair, load: impl FnOnce(&clip::Clip) -> Option<[Weapon; 2]> + Send + 'static) {
		if state(pair) != State::Nothing {
			return;
		}
		let made: Arc<OnceLock<Mutex<Option<Ready>>>> = Arc::default();
		let (d, format, size, cell) = (self.device.clone(), self.config.format, self.real_size(), made.clone());
		let run = move || {
			let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(&d, format, size, pair, load))).unwrap_or_else(|_| Err("the preparation broke off".into()));
			let r = r.map_err(|e| eprintln!("levelup: {:04x} -> {:04x}: {e}; the plain scene plays", pair.0, pair.1)).ok();
			let _ = cell.set(Mutex::new(r));
		};
		if std::thread::Builder::new().name("levelup".into()).spawn(run).is_err() {
			let _ = made.set(Mutex::new(None));
		}
		SLOT.set(Some(Slot { pair, made, sent: false, t: None, text: None }));
	}

	/// The pages' bytes go to the card in a picture before the scene, so that its first picture is not a slow one.
	pub fn levelup_send(&mut self) {
		SLOT.with_borrow_mut(|s| {
			let Some(s) = s.as_mut().filter(|s| !s.sent) else { return };
			let Some(Ok(mut m)) = s.made.get().map(|m| m.lock()) else { return };
			s.sent = true;
			let Some(r) = m.as_mut() else { return };
			let mut enc = self.device.create_command_encoder(&Default::default());
			r.res.send(&mut enc);
			self.queue.sync().submit([enc.finish()]);
		});
	}

	pub(in crate::viewer) fn levelup_draw(&self, enc: &mut wgpu::CommandEncoder, out: &wgpu::TextureView) {
		SLOT.with_borrow_mut(|s| {
			let Some(s) = s.as_mut() else { return };
			let text = s.text.take();
			let (Some(t), Some(Ok(mut m))) = (s.t, s.made.get().map(|m| m.lock())) else { return };
			let Some(Ready { clip, res }) = m.as_mut() else { return };
			// The window image itself, not the size the level is drawn in.
			let whole = out.texture().size();
			let size = (whole.width, whole.height);
			if let Some(text) = text {
				res.card(&self.device, &self.queue.sync(), text, size);
			}
			res.draw(&self.device, &self.queue, enc, out, size, clip, t);
		});
	}
}
