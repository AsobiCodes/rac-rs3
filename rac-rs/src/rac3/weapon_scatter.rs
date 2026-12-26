//! The game raycasts the spread on the trigger field. Each effect actor
//! already sits at the tested end. Its variables hold the moving tail.
use super::{WfxPoint, point, tracks::valid, u32_at};
type V = [f32; 3];
pub(super) fn vec3(ram: &[u8], p: u32) -> Option<V> {
	let a = [u32_at(ram, p)?, u32_at(ram, p + 4)?, u32_at(ram, p + 8)?].map(f32::from_bits);
	valid(a).then_some(a)
}
pub(super) fn publish(ram: &[u8], vars: u32, class: u16, mut p: WfxPoint, out: &mut Vec<WfxPoint>) {
	let Some(origin) = vec3(ram, vars) else { return };
	let Some(tail) = vec3(ram, vars + 0x50) else { return };
	let life = if class == 0x1883 { 17 } else { 12 };
	let Some(left) = u32_at(ram, vars + 0x38).filter(|n| *n > 0 && *n <= life) else { return };
	let span: V = std::array::from_fn(|k| p.pos[k] - origin[k]);
	let len2 = span.iter().map(|x| x * x).sum::<f32>();
	if !(0.00001..=1040.).contains(&len2) {
		return;
	}
	let progress = (0..3).map(|k| (tail[k] - origin[k]) * span[k]).sum::<f32>() / len2;
	let x = progress.clamp(0., 1.);
	p.to = (x < 0.999).then(|| std::array::from_fn(|k| origin[k] + span[k] * x));
	p.normal = Some([left as f32 / life as f32, 0., 0.]);
	if u32_at(ram, vars + 0x34) == Some(1) && left + 2 >= life {
		out.push(point(super::hits::TAG + p.tag - 32, p.id, p.pos));
	}
	out.push(p);
}
