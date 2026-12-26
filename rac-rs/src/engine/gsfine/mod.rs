//! [PC] The console's picture drawn finer: the same packets, prims and registers the software GS (gsfull) draws, on the graphics card with
//! N x N samples per PS2 pixel. Own code. For the PS2 picture of every game (`Frame::overlay` false); the software GS stays the reference
//! and is what runs at 1x. How fine and when: choice.rs (the player's row; RAC_TUNE ps2_scale = 1 to 4 wins). Nothing is made before the first
//! field that is asked for; the pictures go with the last one, the pipelines half a minute later (glue.rs). ps2_cpu=1 lets the software GS
//! draw the same fields beside it (`Frame::rgba` keeps its picture, for comparisons), ps2_log=1 writes the costs every 50 fields.
//!
//! Order of a field: the queue writes the stream (stream.rs) -> `Fine::field` walks it once: uploads go into a PS2 memory of its own,
//! textures are decoded from that (tex.rs), frame buffers are textures (target.rs), runs of prims become draws (blend.rs, shape.rs,
//! fine.wgsl) -> one command buffer -> the shown buffer as a texture the window lays on the screen without a trip through main memory.
//!
//! Not as on the PS2: samples lie closer, so edges and textures from a finer mip level are sharper; the card's rounding can differ by 1 of
//! 255 in a blend; a blend whose prims overlap by the thousand and read the target counts them in groups. Not covered (counted in the
//! log): 8 and 4 bit textures and palettes read out of a drawn frame, 16-bit reads of a 32-bit frame, both read circuits at once.
mod beside;
pub mod blend;
pub mod choice;
mod draw;
mod glue;
pub mod gpu;
mod leave;
mod shape;
pub mod side;
pub mod stream;
mod target;
mod tex;
pub mod warm;

pub use beside::{Beside, Warm, Work};
pub use draw::{Fine, Shown};
pub use glue::{Glue, features, window};

/// A finished fine picture (RGBA8, alpha 0 = opaque in the overlay's convention) of `w` x `h` samples.
#[derive(Clone)]
pub struct FinePic {
	pub tex: std::sync::Arc<wgpu::Texture>,
	pub w: u32,
	pub h: u32,
}
