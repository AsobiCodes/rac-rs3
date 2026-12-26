//! Reticle placement is evaluated against the camera actually being shown,
//! including wall roll, aspect correction and late camera motion.
use super::{Arc, Icon, Texture};
use crate::aim3::Mark;
use rac_engine::viewer::{Camera, project, view_proj};
use std::sync::OnceLock;

fn point(mark: Mark, cam: &Camera, [sw, sh]: [f32;2], rect: [f32;4]) -> Option<[f32; 2]> {
	let [x,y,w,h] = rect;
	if ![sw,sh,w,h].into_iter().all(|v| v > 0. && v.is_finite()) { return None; }
	let Mark::Lock(pos) = mark else { return Some([0.5;2]) };
	let [nx,ny] = project(&view_proj(cam, sw/sh, 0.1, 2000.), pos)?;
	let p = [(sw*(0.5+nx*0.5)-x)/w, (sh*(0.5-ny*0.5)-y)/h];
	p.iter().all(|v| (0.0..=1.0).contains(v)).then_some(p)
}

// A small four-tick sight for direct shots whose original draw list has no
// sight strip. One shared texture, no per-frame texture allocation.
fn ticks(rect: [f32;4]) -> Icon {
	static ART: OnceLock<Arc<Texture>> = OnceLock::new();
	let texture = ART.get_or_init(|| {
		let mut rgba = vec![[0u8;4]; 64*64];
		for (i,c) in rgba.iter_mut().enumerate() {
			let x = ((i % 64) as f32 - 31.5).abs();
			let y = ((i / 64) as f32 - 31.5).abs();
			let (a,b) = (x.min(y), x.max(y));
			if a < 4. && (10.0..=29.0).contains(&b) { *c = [4,14,24,205]; }
			if a < 2. && (12.0..=27.0).contains(&b) { *c = [255;4]; }
		}
		Arc::new(Texture { w: 64, h: 64, rgba })
	});
	let h = 0.019;
	let w = h * rect[3] / rect[2].max(1.);
	let corners = [[-w,-h], [w,-h], [w,h], [-w,h]];
	Icon { texture: texture.clone(), corners, uv:[0.,0.,1.,1.], colour:[0.85,1.,1.,1.] }
}

pub(super) fn place(original: Option<&Icon>, mark: Mark, cam: &Camera, screen: [f32;2], rect: [f32;4]) -> Option<Icon> {
	let to = point(mark, cam, screen, rect)?;
	let mut icon = original.cloned().unwrap_or_else(|| ticks(rect));
	for (k,v) in to.into_iter().enumerate() {
		let centre = icon.corners.iter().map(|p| p[k]).sum::<f32>() * 0.25;
		for p in &mut icon.corners { p[k] += v-centre; }
	}
	if matches!(mark, Mark::Lock(_)) { icon.colour = [1., 0.38, 0.18, icon.colour[3]]; }
	Some(icon)
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn magnetic_roll_reverses_projected_offset() {
		let mut c = Camera { pos:[0.;3], yaw:0., pitch:0., tan_half:0.5, up:[0.,0.,1.] };
		let screen = [1920.,1080.];
		let rect = [240.,0.,1440.,1080.];
		let p = |c: &Camera| point(Mark::Lock([10.,-1.,1.]), c, screen, rect).unwrap();
		let a = p(&c);
		c.up[2] = -1.;
		let b = p(&c);
		assert!(a[0]>0.5 && b[0]<0.5 && a[1]<0.5 && b[1]>0.5);
		assert!(point(Mark::Lock([-1.,0.,0.]), &c, screen, rect).is_none());
		let icon = place(None, Mark::Centre, &c, screen, rect).unwrap();
		assert!((icon.corners[0][0]+icon.corners[2][0]-1.).abs()<1e-5);
	}
}
