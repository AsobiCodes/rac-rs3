//! Project the port and foot materials onto the depth-writing geometry.
//! No second robot silhouette, inferred cadence or synthetic deployment event.
use super::{look_power::tune, look_ry3no::{Brush, V}, parts::At};

pub(super) fn shell(brush: &mut Brush<'_>, at: &At<'_>, r: f32, right: V, up: V) -> f32 {
	let gain = tune("wfx_agents_ports", 1.);
	let lift = brush.p.size[0];
	let mut c = brush.card(at, 9, 2.*r, gain);
	c.g[2] = -6.;
	c.b[..3].copy_from_slice(&right);
	c.c1 = [up[0],up[1],up[2],lift];
	brush.out.push(c);
	// The pack provides the exact anchor offset. A moving foot glint
	// covers only the observed step. Stationary agents get no streak.
	if let Some(&last) = at.hist.get(1).filter(|_| at.to.is_some()) {
		let foot = |[x,y,z]: V| [x,y,z-lift];
		let step = [foot(at.pos),foot(last)];
		brush.sheet(at, &step, 11, 2.*r*7./24., gain);
		brush.sheet(at, &step, 12, 2.*r*9./24., gain);
	}
	gain
}
