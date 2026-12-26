//! [PC] Where the game's own code comes from (GAME_LIBRARY.md), in one place: linked into the exe (our test builds: the exe's feature `rec`), or
//! `<root>/generated/rac3_game.dll`, made from the player's disc by setup (the public exe holds none of it). `RAC3_GAME_LIB=path`: another file.
use ee_oracle::gamelib;
use std::path::PathBuf;

fn place() -> Option<PathBuf> {
	std::env::var_os("RAC3_GAME_LIB").map(PathBuf::from).or_else(|| rac_engine::install_root().ok().map(|r| r.join("generated").join(if cfg!(windows) { "rac3_game.dll" } else { "librac3_game.so" })))
}

static LINKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// [P84 GATE] The part of the library with the code of `map` alone, `rac3_map_NN.dll` beside the first one (boot code and the first map). Called at
/// every arrival; a second call for a map does nothing, and a map without a file of its own is no error (its code is in the first one, or it runs
/// in the interpreter).
pub fn open_map(map: u32) -> Result<(), String> {
	static OPEN: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
	if LINKED.load(std::sync::atomic::Ordering::Relaxed) {
		return Ok(());
	}
	let mut done = OPEN.lock().unwrap_or_else(|e| e.into_inner());
	if done.contains(&map) {
		return Ok(());
	}
	let Some(p) = place().map(|p| p.with_file_name(if cfg!(windows) { format!("rac3_map_{map:02}.dll") } else { format!("librac3_map_{map:02}.so") })) else { return Ok(()) };
	if !p.is_file() {
		return Ok(()); // asked again at the next arrival: it may still come
	}
	load(&p)?;
	done.push(map);
	Ok(())
}

/// Opens the library when no code is linked (`linked`). Err: the text for the box. After the disc was named (`ver::set`), before the machine is made.
pub fn open(linked: bool) -> Result<(), String> {
	LINKED.store(linked, std::sync::atomic::Ordering::Relaxed);
	if linked {
		return Ok(());
	}
	let again = |why: &str| format!("The game's own code, made from your disc, cannot be used:\n{why}\n\nRun {} again.", rac_engine::setup_name!());
	let p = place().ok_or_else(|| again("there is no installed game"))?;
	if !p.is_file() {
		return Err(again(&format!("{} is not there", p.display())));
	}
	load(&p).map_err(|e| again(&e))
}

fn load(p: &std::path::Path) -> Result<(), String> {
	let t0 = std::time::Instant::now();
	// SAFETY: our own library; it is never unloaded (`forget`), its offer is checked in `adopt` before anything of it is used.
	let o = unsafe {
		let lib = libloading::Library::new(p).map_err(|e| e.to_string())?;
		let open: gamelib::Open = *lib.get::<gamelib::Open>(gamelib::OPEN).map_err(|e| e.to_string())?;
		std::mem::forget(lib);
		let o = gamelib::adopt(open(&gamelib::SLOW, ee_oracle::ver::disc() as u32), rac_engine::gsfull::vu1aot::shape())?;
		rac_engine::gsfull::vu1aot::adopt(o.vu1, o.vu1_len);
		o
	};
	eprintln!("rac3: game library {}: {} sets, {} VU1 programs, {} ms", p.display(), o.nsets, o.vu1_len, t0.elapsed().as_millis());
	Ok(())
}
