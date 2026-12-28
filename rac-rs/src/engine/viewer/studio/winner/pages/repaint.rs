//! Snapshot layer numbers on render. Only CPU data crosses the join.
use super::super::{
	Stage,
	crowd::{halves, veil},
};
use super::{early, prepared::Levels, upload_levels};
use crate::viewer::GatedQueue;
use rac_formats::level::Texture;
use std::sync::Arc;

pub(in crate::viewer) struct Plan {
	cover: bool,
	layers: Option<(u32, Option<u32>)>,
}

pub(in crate::viewer) struct Paint {
	cover: Option<veil::Cover>,
	writes: Vec<(u32, Arc<Levels>)>,
}

impl Plan {
	pub(in crate::viewer) fn prepare(&self, image: &Texture) -> Option<Paint> {
		let cover = self.cover.then(|| veil::cover_of(image));
		let writes = match self.layers {
			None => Vec::new(),
			Some((a, None)) => {
				if image.w == 0 || image.h == 0 || image.w.checked_mul(image.h)? != image.rgba.len() {
					return None;
				}
				vec![(a, early::levels(image))]
			}
			Some((a, Some(b))) => {
				let (x, y) = if let Some([x, y]) = early::on_demand(image) {
					(x, y)
				} else {
					let [top, low] = halves(image)?;
					rayon::join(|| early::levels(&top), || early::levels(&low))
				};
				vec![(a, x), (b, y)]
			}
		};
		Some(Paint { cover, writes })
	}
}

impl Stage {
	pub(in crate::viewer) fn repaint_plan(&self, key: u32) -> Option<Plan> {
		let cast = self.actors.as_ref()?;
		let cover = cast.check_cover(key);
		let layers = cast.crowd.as_ref().and_then(|c| c.repaint_layers(key));
		(cover || layers.is_some()).then_some(Plan { cover, layers })
	}

	pub(in crate::viewer) fn paint(&mut self, q: &GatedQueue, key: u32, paint: Paint) {
		let Some(cast) = &mut self.actors else { return };
		if let Some(now) = paint.cover {
			cast.apply_cover(key, now);
		}
		if paint.writes.len() == 2
			&& let Some(c) = &cast.crowd
		{
			c.companion_changed();
		}
		if paint.writes.is_empty() {
			return;
		}
		let _span = crate::viewer::profile::span("page_refresh");
		for (layer, levels) in paint.writes {
			if upload_levels(q, &self.renderer.bank1, layer, &levels).is_none() {
				eprintln!("winner refresh: key={key:08x} layer={layer} bank1 upload failed");
			}
		}
	}
}
