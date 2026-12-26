//! [PC] [P6b] Texture packs for R&C3's RAM mobies (Ratchet, weapons, effect classes): their textures are read from GS memory
//! (`texreq`), which names each one with its PCSX2 name (engine `gsfull/texreq_name.rs`) while a pack is enabled. `scene_draw.rs`
//! asks `swap` for each such texture when it builds a class and every field for the ones still waiting for their file.
use rac_engine::gsfull::layer_repl::Repl;
use rac_engine::gsfull::texreq_name;
use rac_formats::level::Texture;

/// What the enabled packs have for the GS texture of TEX0 word `t0`.
pub enum Swap {
	/// Nothing (no pack, no file): the texels read from GS memory stay.
	None,
	/// The file is still decoding: asked again next field.
	Pending,
	/// The pack's image (any size).
	Done(Texture),
}

/// A textures mod is enabled (otherwise `swap` is always `None`).
pub fn on() -> bool {
	rac_engine::texpack::hudrepl::enabled()
}

/// [P6c] The pack's image for the level-file moby texture `key` (`texture_key(Moby, n)`).
pub fn swap_key(key: u32) -> Swap {
	match texreq_name::replacement_for_key(key) {
		Repl::None => Swap::None,
		Repl::Pending => Swap::Pending,
		Repl::Done(t) => Swap::Done(Texture { w: t.w, h: t.h, rgba: t.rgba }),
	}
}

/// The pack's image for `t0`.
pub fn swap(t0: u64) -> Swap {
	match texreq_name::replacement(t0) {
		Repl::None => Swap::None,
		Repl::Pending => Swap::Pending,
		Repl::Done(t) => Swap::Done(Texture { w: t.w, h: t.h, rgba: t.rgba }),
	}
}
