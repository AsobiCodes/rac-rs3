//! GS-full: the game's own complete picture. ee-oracle runs the retail EE code and hands every graphics DMA transfer of
//! a field over as a `Job`; this module runs the VIF1 stream and the VU1 microprograms (`vif`, `vu1`, `vu1aot`) and
//! rasterises all three GIF paths with a software GS (`gs`, `gs_raster`, `gs_queue`, `gs_mem`), then shows the display
//! buffer. `pipe` ties it together and runs it on a thread of its own (retail mode, RAC_GSFULL=1 / `--gsfull`).
//! R&C2: its VU1 program table
//! (`vif_rc2`), the timed XGKICK (`vu1_kick`), the HUD overlay mode (`overlay`, `gs_overlay`, `ovl_pipe`: the GS draws only
//! the HUD and the effect programs over the pack's world picture), textures read back from VRAM (`texreq`), water batches (`water`).
pub mod crtc;
pub mod direct;
pub mod fx_native;
pub mod cut;
pub mod grab;
pub mod gs;
pub mod gs_mem;
pub mod gs_queue;
pub mod gs_cover;
pub mod gs_bloom; // [b14 S3] R&C3: the retail bloom chain is not rasterized in overlay fields while the native glow draws
pub mod gs_front;
pub mod gs_zlazy; // [b74 ZL] the front layer's Z-only moby prims drawn only where the moby depth is read
pub(crate) mod gs_fine; // [PC] the finer PS2 picture's tap (crate::gsfine)
pub mod gs_fill; // [R3] a flash over the whole screen: one colour for the field, never overlay pixels
pub mod gs_dim; // [R3] the shown buffer of an overlay field: a held picture and a fade drawn straight into it
pub mod gs_mask; // [R3] the frame alpha under an overlay field's HUD draws (a screen wipe of mask passes)
pub mod gs_raster;
pub mod gstime; // [R3] RAC_GSTIME: per-stage timing + per-field hash of the overlay GS stage (off by default)
pub mod layer_repl;
pub mod menu_model; // [b37 WX2] the menu model natively (rac3 setter, default off)
pub mod layer_tris;
pub mod layer_edges;
pub mod orphan;
pub mod overlay;
pub mod ovl_pipe;
pub mod beside; // [PC] the whole PS2 picture beside the overlay of the same field (split view)
pub mod capture_fields;
pub mod ovl_snap;
pub mod ovl_vote;
pub mod pipe;
pub(crate) mod p1log; // [b22 W2] RAC_P1LOG: one VU1 program's XGKICK packets (debug, off by default)
mod primlog;
mod trxlog;
pub mod texcheck;
pub mod texreq;
pub mod texreq_screen;
pub mod texreq_mips;
pub mod texreq_name; // [P6b]
pub mod texreq_resident; // [b46 U5]
pub mod vif;
mod unpack_fast; // [P87] SSE4.1, vif.rs `unpack_core`
pub mod vu1;
mod vu1_path;
pub mod vif_rc2;
pub mod vu1aot;
pub mod water;
pub mod water_takes; // [R3] another picture under a kept TEX0 word inside one field
pub mod water_fit; // [b73 F] camera-built liquid batches re-cut for the shown camera (R3-LIQUID-FLICKER)
pub mod wide;
pub mod zlayer;
