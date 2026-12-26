//! [b24 V3] Debug probe of the tie colour path (env-gated, default off): `RAC3_TIECOL_LOG=1` prints, for the first 40 redraws
//! the capture handed colours, how many records arrived, how many changed (`store`) and how many the engine took
//! (`Gpu::set_tie_colours` true). `RAC3_TIECOL_FORCE=r,g,b` writes that colour (0x80 = 1.0) into every tie once, so a run shows
//! whether the engine's tie colours reach the picture at all.
use rac_engine::viewer::Gpu;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static LINES: AtomicU32 = AtomicU32::new(0);
static FORCED: AtomicBool = AtomicBool::new(false);

fn log_on() -> bool {
	static P: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*P.get_or_init(|| std::env::var("RAC3_TIECOL_LOG").is_ok())
}

fn force() -> Option<[f32; 4]> {
	static P: std::sync::OnceLock<Option<[f32; 4]>> = std::sync::OnceLock::new();
	*P.get_or_init(|| {
		let v = std::env::var("RAC3_TIECOL_FORCE").ok()?;
		let c: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
		(c.len() == 3).then(|| [c[0], c[1], c[2], 128.0])
	})
}

/// One `TieCols::apply`: `ties` = (engine index, colour count) of every tie with a colour layout.
pub fn note(gpu: &mut Gpu, ties: impl Iterator<Item = (usize, usize)>, got: usize, stored: usize, taken: usize) {
	if let Some(c) = force() {
		if !FORCED.swap(true, Ordering::Relaxed) {
			let (mut n, mut ok) = (0, 0);
			for (at, len) in ties {
				n += 1;
				ok += gpu.set_tie_colours(at, &vec![c; len]) as usize;
			}
			eprintln!("rac3: v3 tiedbg: forced {c:?} into {ok} of {n} ties");
		}
	}
	if log_on() && got > 0 && LINES.fetch_add(1, Ordering::Relaxed) < 40 {
		eprintln!("rac3: v3 tiedbg: {got} records sent, {stored} changed, {taken} taken by the engine");
	}
}

/// One record the capture changed: its raw words' mean and the engine colours' mean (first 200 lines).
pub fn changed(i: u32, at: usize, w: &[u32], cols: &[[f32; 4]]) {
	if !log_on() || LINES.fetch_add(1, Ordering::Relaxed) >= 200 {
		return;
	}
	let m = |it: &mut dyn Iterator<Item = [f32; 4]>| {
		let (mut s, mut n) = ([0f32; 4], 0f32);
		for c in it {
			(0..4).for_each(|k| s[k] += c[k]);
			n += 1.0;
		}
		s.map(|v| (v / n.max(1.0)).round())
	};
	let raw = m(&mut w.iter().map(|&x| x.to_le_bytes().map(|b| b as f32)));
	let eng = m(&mut cols.iter().copied());
	eprintln!("rac3: v3 tiedbg: record {i} -> tie {at}: {} words mean {raw:?}, engine colours {} mean {eng:?}", w.len(), cols.len());
}
