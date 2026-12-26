//! The native keyboard + mouse system (v0.5.1, design `our notes`): inputs (key, mouse button, wheel notch) -> actions (per
//! layer, two slots each) -> outputs (a pad bit, a stick direction, a PC action). Game-neutral: a game pack hands over its action
//! table (`pack::Pack::kbm`); the retail game code still reads a PS2 pad, which only the last step (`eval`) produces.
//!
//! [b159 CONTROLS2] Controls 2.0: the keys mean what the player does in the SITUATION he is in (`sit`), the rows and layouts are the
//! engine's (`rows`), `hand` keeps toggles / ramps / the interaction key, `opts` the options, `weapons` the weapon keys, `prompt` the key
//! names, `page` the option page.
//!
//! - `types`: Input / Output / Layout / ActionDef / Table, the Menu layer's MenuKey.  - `binds`: assign / clear / reset / shared.
//! - `eval`: layers with shadowing, today's stick rule.  - `file`: `kbm=` text, the conversion of an old `keys=` line, the old
//!   24-function view for the classic page.  - `live`: the global state + the capture machine.  - `padeval`: the controller's actions.  - `padfile`: `gamepad=` text + the conversion of an old `pad=` line.  - `names`, `generic` (R&C2's table).

pub mod binds;
pub mod eval;
pub mod file;
pub mod generic;
pub mod live;
pub mod menu_latch; // [b159 CONTROLS2] R&C3's own menu latch (Classic PC)
pub mod names;
pub mod padeval;
pub mod padfile;
pub mod types;
// [b159 CONTROLS2] situations, layouts, options, weapon keys, page model (our notes)
pub mod hand;
pub mod opts;
pub mod page;
pub mod page_ui;
pub mod prompt;
pub mod rows;
pub mod sit;
pub mod steer;
pub mod weapons;

pub use binds::Binds;
pub use eval::{eval, Ctx, Out};
pub use padeval::{eval_pad, PadEval};
pub use hand::Hand;
pub use live::*;
pub use prompt::{key_name, stick_name_in};
pub use sit::{change_gen, play, set_play, Axis, AxisMap, AxisOut, Offer, Play, Sit, Sits};
pub use types::*;

/// Tests that use the global live state (init / capture) take this lock.
#[cfg(test)]
pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[cfg(test)]
mod pad_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests2;
