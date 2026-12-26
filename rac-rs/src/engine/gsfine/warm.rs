//! The finer picture's pipelines, made on threads of their own: the first time on a PC the driver needs seconds for them (17 of them: 2.4
//! to 6.6 s on an RTX 5070 Ti), and the first F1 stood still for that long. They begin with the first
//! field the finer picture is asked for; until they are ready the software GS shows its 1x picture.
use super::blend::{Key, Mix};
use super::gpu::Kit;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// At most; a processor with few threads keeps most of them for the game.
const THREADS: usize = 4;

/// Every pipeline the usual registers can ask for (blend.rs `passes`); the driver's work is one program per mix and cut, so the first of
/// each come first.
pub fn keys(dual: bool) -> Vec<Key> {
	let mixes: &[Mix] = if dual { &[Mix::Add, Mix::Put, Mix::Shader, Mix::RevSub, Mix::Scale, Mix::Sub] } else { &[Mix::Put, Mix::Shader] };
	let mut v = Vec::new();
	for &mix in mixes {
		let masks: &[u32] = if mix == Mix::Put { &[15, 7, 0, 8] } else { &[15, 7] };
		for &mask in masks {
			for ztst in [2, 1, 3] {
				for zwrite in [true, false] {
					for cut in [true, false] {
						if cut || mix != Mix::Shader {
							v.push(Key { mix, mask, ztst, zwrite, cut });
						}
					}
				}
			}
		}
	}
	let mut seen = Vec::new();
	let (mut first, rest): (Vec<Key>, Vec<Key>) = v.into_iter().partition(|k| {
		let new = !seen.contains(&(k.mix, k.cut));
		if new {
			seen.push((k.mix, k.cut));
		}
		new
	});
	first.extend(rest);
	first
}

/// All of them; returns when they are made. None: `stop` said so in between (the program ends).
pub fn make(dev: &wgpu::Device, text: &str, stop: fn() -> bool) -> Option<Kit> {
	let mut kit = Kit::new(dev, text);
	let list = keys(kit.dual);
	let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
	std::thread::scope(|s| {
		for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get() / 4).clamp(1, THREADS) {
			s.spawn(|| {
				while let Some(&k) = list.get(next.fetch_add(1, Ordering::Relaxed)).filter(|_| !stop()) {
					let p = kit.pipe(dev, k);
					out.lock().unwrap_or_else(|e| e.into_inner()).push((k, p));
				}
			});
		}
	});
	kit.pipes.extend(out.into_inner().unwrap_or_else(|e| e.into_inner()));
	(!stop()).then_some(kit)
}

#[cfg(test)]
mod tests {
	use super::super::{blend::passes, stream::FCtx};
	use super::*;

	#[test]
	fn the_usual_registers_need_no_other_pipeline() {
		let all = keys(true);
		for alpha in [0x44u64, 0x48, 0x42, 0x49, 0x54, 0x46, 0x64, 0x58, 0xa8] {
			for test in [0x30000u64, 0x5360b, 0x5340b, 0x51001, 0x35001, 0x3308b, 0x50000, 0x70000] {
				for (at, zwrite, fbmsk) in [(0x40, 1, 0), (0, 0, 0), (0x40, 1, 0xff_ffff), (0x40, 0, 0xff00_0000)] {
					let c = FCtx { at, alpha, test, zwrite, fbmsk, bits: 4, ..Default::default() };
					for p in passes(&c) {
						assert!(all.contains(&p.key) || p.key.mask == 8, "{:?}", p.key);
					}
				}
			}
		}
	}
}
