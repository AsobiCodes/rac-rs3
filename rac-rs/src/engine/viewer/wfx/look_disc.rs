//! The face uses the model frame. The wake uses the swept positions, so
//! spinning the hub does not make the trail corkscrew or cut across a turn.
use super::{look_power::tune, look_ry3no::{Brush, V}, parts::At};

pub(super) fn face(brush: &mut Brush<'_>, at: &At<'_>, path: &[V], r: f32, x: V, y: V) -> f32 {
	let dot = |a: V, b: V| a[0]*b[0]+a[1]*b[1]+a[2]*b[2];
	if dot(x,y).abs() > 0.1 { return 0.; }
	let gain = tune("wfx_disc_edge", 0.68).min(2.) / 0.68;
	// G35: 61 units of luminous rim occupy 79 units including the bloom.
	let mut c = brush.card(at, 7, 2.*r*79./61., gain);
	c.b[..3].copy_from_slice(&x);
	c.c1[..3].copy_from_slice(&y);
	c.f[3] = 61./79.;
	if let Some(prev) = path.get(1) {
		let travel = std::array::from_fn(|k| at.pos[k]-prev[k]);
		c.f[1] = dot(x,travel);
		c.f[2] = dot(y,travel);
	}
	brush.out.push(c);
	brush.sheet(at, path, 8, 2.*r*51./61., gain);
	gain
}
