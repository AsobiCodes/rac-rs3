//! Share the existing supporter painters. Fit the sheets to the level 18 wall
//! visible from the player's saved viewpoint, never to the garage coordinates.
use rac_engine::pack::WorldArt;
use rac_formats::physics::{qmask, World};
use std::sync::{
	atomic::{AtomicBool, Ordering},
	OnceLock,
};
#[path = "../rac1/kofi/achieve.rs"]
mod achieve;
#[path = "../rac1/kofi/canvas.rs"]
mod canvas;
#[path = "../rac1/kofi/desynkro.rs"]
mod desynkro;
#[path = "../rac1/kofi/fans_a.rs"]
mod fans_a;
#[path = "../rac1/kofi/fans_b.rs"]
mod fans_b;
#[path = "../rac1/kofi/font.rs"]
mod font;
#[path = "../rac1/kofi/hand.rs"]
mod hand;
#[path = "../rac1/kofi/people.rs"]
mod people;
#[path = "../rac1/kofi/rng.rs"]
mod rng;
#[path = "../rac1/kofi/roster.rs"]
mod roster;
#[path = "../rac1/kofi/scenes.rs"]
mod scenes;
#[path = "../rac1/kofi/shapes.rs"]
mod shapes;
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct Placement {
	pub c: [f32; 3],
	pub facing: f32,
	pub w: f32,
	pub tilt: f32,
}
static READY: OnceLock<WorldArt> = OnceLock::new();
static BUSY: AtomicBool = AtomicBool::new(false);
static ON: AtomicBool = AtomicBool::new(false);
pub fn set(on: bool) {
	ON.store(on, Ordering::Relaxed)
}

fn hit(world: &World, s: f32, z: f32) -> Option<[f32; 3]> {
	let a = [378.48 - 0.61 * s, 316.99 + 0.79 * s, z];
	let b = [a[0] - 7.9, a[1] - 6.1, z];
	let h = world.line(a, b, qmask::TWO_SIDED)?;
	Some([h.p[0] + 0.065, h.p[1] + 0.05, z])
}
fn paint(world: &World) -> WorldArt {
	let mut sheets = vec![];
	for i in 0..roster::ROSTER.len() {
		let col = (i % 6) as f32;
		let s = (col - 2.0) * 1.12;
		let z = 101.55 + (i / 6) as f32 * 0.93;
		let Some(left) = hit(world, s - 0.48, z) else { continue };
		let Some(right) = hit(world, s + 0.48, z) else { continue };
		let width = ((right[0] - left[0]).powi(2) + (right[1] - left[1]).powi(2)).sqrt();
		if !(0.9..1.35).contains(&width) {
			continue;
		}
		let d = scenes::draw(i);
		let h = width * d.h as f32 / d.w as f32 * 0.5;
		let [a, b, _] = left;
		let [c, e, _] = right;
		sheets.push((
			rac_formats::level::Texture {
				w: d.w,
				h: d.h,
				rgba: d.rgba,
			},
			[[a, b, z + h], [c, e, z + h], [c, e, z - h], [a, b, z - h]],
		));
	}
	eprintln!("rac3-supporters: {} wall sheets", sheets.len());
	WorldArt {
		sheets,
		tint: [0.85, 0.82, 0.79, 1.],
	}
}
pub fn world_art(level: usize) -> Option<&'static WorldArt> {
	if level != 18 || !ON.load(Ordering::Relaxed) {
		return None;
	}
	if READY.get().is_none() && !BUSY.load(Ordering::Relaxed) {
		let w = crate::cam3_hand::terrain_for(level)?;
		if !BUSY.swap(true, Ordering::Relaxed) {
			if std::thread::Builder::new()
				.name("supporter art".into())
				.spawn(move || {
					let _ = READY.set(paint(&w));
				})
				.is_err()
			{
				BUSY.store(false, Ordering::Relaxed)
			}
		}
	}
	READY.get()
}
