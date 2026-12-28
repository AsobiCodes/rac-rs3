//! A skipped GS field may supply positions for a redraw. Never run its
//! side effects (weapons, rain tracking, blast ownership, trails or feeds).
use super::{Layers, View, held_box, hero_spheres, nearby_held, project_one, projection};
use crate::shared::Shared;
use rac_engine::gsfull::{layer_tris::z_offset_for, ovl_pipe::PriorLayers};
use std::collections::VecDeque;

pub(crate) fn want_prior() -> bool {
	rac_engine::devtune::f32("packet_prior", 0.) > 0.5
		&& crate::options::smoothing() && crate::split_view::smooth()
}

/// Require the rows of both displayed fields and the one between.
/// The native ring buffers reset on travel, and the pool also resets
/// on rewinds. Do not accept view_at's usual older-camera fallback.
fn adjacent<T>(rows: &VecDeque<(u64, T)>, end: u64) -> Option<(&T, &T)> {
	let i = rows.iter().rposition(|r| r.0 == end)?;
	if rows.get(i.checked_sub(2)?)?.0 != end.checked_sub(2)? || rows[i - 1].0 != end - 1 {
		return None;
	}
	Some((&rows[i - 1].1, &rows[i].1))
}

impl Layers {
	pub(crate) fn can_recover(&self, previous: u64, level: usize) -> bool {
		want_prior() && self.history.at_level(previous, level)
	}

	/// Called once, after the current field's events and camera cut decision.
	pub(crate) fn recover(&mut self, sh: &Shared, level: usize, field: u64, prior: Option<PriorLayers>, view: Option<View>) {
		let _span = rac_engine::viewer::profile::span("packet_prior");
		let paired = prior.zip(view).and_then(|(p, v)| self.restore(sh, level, field, p, v)).unwrap_or(0);
		if rac_engine::devtune::f32("packet_prior", 0.) > 1.5 {
			eprintln!("packet_prior field={field} attempt=1 paired={paired} reset={}", u8::from(paired == 0));
		}
	}

	fn restore(&mut self, sh: &Shared, level: usize, field: u64, prior: PriorLayers, current: View) -> Option<usize> {
		if prior.field.checked_add(1) != Some(field) || !self.history.at_level(field, level)
			|| !self.history.has_glows() || !crate::smooth::fraction().is_some_and(|t| (0.0..1.0).contains(&t))
		{
			return None;
		}
		let camera_field = field.checked_sub(crate::field_lag::view())?;
		let body_field = field.checked_sub(crate::field_lag::mobies())?;
		let with_held = rac_engine::devtune::f32("fx_held", 1.) >= 0.5;
		let (view, list, weapon, old_pool, now_pool) = {
			let s = sh.native.lock().ok()?;
			if !s.live || !s.world_ok || s.lights_level != level as i32 { return None; }
			let (a, b) = adjacent(&s.views, camera_field)?;
			if *b != current { return None; }
			let (list, _) = adjacent(&s.mobies, body_field)?;
			let (old, now) = adjacent(&s.bursts, camera_field)?;
			let weapon = if with_held && let Some(m) = nearby_held(list, a.eye, &prior.layers) {
				let class = s.classes_at(body_field - 1).find(|c| c.hdr == m.hdr)?;
				// The normal placement uses the latest decoded class. A
				// weapon swap makes ownership of the glow ambiguous.
				if s.moby_classes.iter().find(|c| c.hdr == m.hdr)?.model != class.model { return None; }
				Some((m.clone(), class.class.clone()))
			} else { None };
			(*a, list.clone(), weapon, old.clone(), now.clone())
		};

		let hero = hero_spheres(&list);
		let mut camera = projection(&view, z_offset_for(prior.field));
		if let Some((m, class)) = weapon {
			camera.held = Some(held_box(&m, &class, Some(&mut self.held_bounds))?);
		}
		let fast = rac_engine::devtune::f32("packet_share", 0.) > 0.5;
		let (mut world, mut boards) = self.history.buffers(prior.layers.len());
		// Blast rings and barriers only remove non-billboards, rain only
		// non-additive strips, and scene/trail filters only non-effects.
		// Retain mixed groups here so recover_glows can reject them.
		for tri in &prior.layers {
			if tri.world.is_none() || !tri.additive || tri.replace || tri.zwrite || tri.id == 0 { continue; }
			if let Some((t, b)) = project_one(&camera, tri, &hero, fast) {
				world.push(t);
				boards.push(b);
			}
		}
		// These two filters use just the sample's ownership lists. Never
		// supply the current packet's source IDs to a skipped-field filter.
		let mut unused = vec![(); world.len()];
		if !old_pool.water.is_empty() {
			crate::water_fx::filter(prior.field, &old_pool.water, &mut world, &mut boards, &mut unused);
		}
		crate::weapon_shape::filter(&old_pool.loose, &mut world, &mut boards, &mut unused);
		Some(self.history.recover_glows(world, boards, &old_pool.smoke, &now_pool.smoke))
	}
}
