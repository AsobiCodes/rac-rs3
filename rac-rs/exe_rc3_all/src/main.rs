// The R&C3 exe (rac3-play): the R&C3 pack on the engine (crate rac3, ../../src/rac3) plus the recompiled retail code (ee-game-rc3).
#![cfg_attr(all(windows, feature = "windows_gui"), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
	#[cfg(feature = "rec")]
	rac3::set_register(ee_game_rc3::register);
	rac3::main()
}
