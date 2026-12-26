//! The title page: the sign over the stage, Ratchet and Clank on it.
use super::{
	Page,
	sign::{Picture, Sign},
};
use crate::ui::{
	kit::Scale,
	prim::{Prim, Rect},
};

/// `t`: seconds since the menu opened. The pictures returned belong into the atlas before the page is painted.
pub fn title(out: &mut Vec<Prim>, p: &mut Page, model: Option<u16>, sign: &mut Sign, t: f32, sc: &Scale) -> Vec<Picture> {
	p.model(model, None);
	p.grounded = true;
	p.still = true;
	p.heading = 0.22;
	p.body = Rect::new(627., 171., 380., 380.);
	sign.frame(t, Rect::new(256., 30., 768., 128.), sc, out)
}
