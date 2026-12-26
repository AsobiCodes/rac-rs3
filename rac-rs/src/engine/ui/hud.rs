//! Modern 3.0 gameplay overlay: what the pack hands in for one picture. Drawn by `hud_slant.rs`.
use super::instruments::{Contact, Mark, Radar, Rail};
use super::prim::Prim;

#[derive(Clone)]
pub struct Frame {
    pub corners: bool,
    pub scale: f32,
    pub panels: [Option<Panel>; 22],
    // A cold atlas requests work even when no panel could be replaced.
    pub request: [Option<u16>; 3],
}

/// `panels`: 0 weapon, 1 health, 2 bolts, 3 arena round (`hud_round.rs`), 4 ship hull, 5 timer, 6..=10 notices and prompts (10 = interaction),
/// 11 cannon controls, 13 timer with a count, 14 timer, 15 tokens. The rest is not drawn.
#[derive(Clone, Default)]
pub struct Panel {
    // [UI-H]
    pub vehicle_percent: bool,
    pub button: Option<super::prim::GlyphKind>,
    pub keycap: Option<String>,
    pub actions: [Option<super::retail_text::Span>; 3],
    pub anchor: [f32;2],
    // [/UI-H]
    pub lines: [String; 5],
    pub fill: [f32; 2],
    pub models: [Option<u16>; 3],
    pub icons: [Option<u32>; 3],
    pub icon_names: [String;3],
    pub icon_weight: [f32; 3],
    pub extra: Option<f32>,
    pub alpha: f32,
    pub line_alpha: [f32; 5],
    pub warning: f32,
    pub flash: f32,
}

/// The parts read at the game's own paint calls, for the same picture: they may be there without a `Frame` (all panels faded out).
#[derive(Clone, Default)]
pub struct Live {
    pub corners: bool,
    pub scale: f32,
    pub radar: Option<Radar>,
    pub contacts: Vec<Contact>,
    pub heading: Option<Mark>,
    pub rails: Vec<Rail>,
    /// A count with its picture.
    pub tally: Option<(String, Option<Mark>)>,
    /// What a bar without a picture is called.
    pub word: String,
}

impl Live {
    pub fn is_empty(&self) -> bool {
        self.radar.is_none() && self.rails.is_empty() && self.tally.is_none()
    }
}

/// The whole overlay. `clearance` = height of a toast at the top right, of a box at the bottom left and of the picture's own black
/// bars, as shares of the window's height.
pub fn scene(frame: Option<&Frame>, live: Option<&Live>, width: u32, height: u32, clearance: [f32; 3]) -> Vec<Prim> {
    super::hud_slant::scene(frame, live, width, height, clearance)
}
