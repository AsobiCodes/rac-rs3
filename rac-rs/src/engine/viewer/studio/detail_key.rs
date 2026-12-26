//! Content identity for a local cosmetic. No addresses, animator time or texture handles.
use rac_formats::mobies::MobyClass;
pub fn key(c: &MobyClass) -> u64 {
	let mut id = 0xcbf29ce484222325u64;
	let mut add = |k: u32| id = (id ^ u64::from(k)).wrapping_mul(0x100000001b3);
	add(c.mesh.positions.len() as u32);
	add(c.mesh.faces.len() as u32);
	add(c.joints as u32);
	for v in &c.mesh.positions {
		v.iter().for_each(|x| add(x.to_bits()));
	}
	for v in &c.mesh.uvs {
		v.iter().for_each(|x| add(x.to_bits()));
	}
	for t in &c.skin {
		t.joints.iter().for_each(|&x| add(x as u32));
		t.weights.iter().for_each(|x| add(x.to_bits()));
	}
	for (_, f) in &c.mesh.faces {
		f.iter().for_each(|&x| add(x));
	}
	id
}
