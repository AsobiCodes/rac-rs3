//! PAL level 19. A translucent shell covers the cyan terrain in q204/205.
//! [b72 I2] The terrain's own colours come from the game's RAM (world.rs `game_lit`); the level 19 vertex boost that stood here
//! (x1.25 / 1.55 / 1.35 on ice-only vertices) washed the tile tops out and is gone.
use rac_formats::mesh::Mesh;

/// The two horizontal skins of the frozen lake are 72 cm apart. The
/// material draws both ways (packet mode FE) without a depth write.
/// Where an opening exposes the far skin it darkens the wall a second
/// time. Give the two skins opposite facing using the authored normals.
/// Leave the vertical rims, texture bits and original strip order alone.
pub fn shell(level: u32, id: Option<u16>, mesh: &mut Mesh) {
	use rac_formats::mobies::{CULL_BACK, CULL_FRONT};
	if level != 19 || id != Some(0x1c2b) { return; }
	for (key, vertices) in &mut mesh.faces {
		if *key & (CULL_FRONT | CULL_BACK) != 0 { continue; }
		let [a, b, c] = vertices.map(|i| i as usize);
		let (Some(p), Some(q), Some(r)) = (mesh.positions.get(a), mesh.positions.get(b), mesh.positions.get(c)) else { continue };
		if p[2] != q[2] || q[2] != r[2] { continue; }
		let Some(n) = mesh.normals.get(a) else { continue };
		if n[2].abs() < 0.99 { continue; }
		let area = (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
		if area.abs() > 1e-8 {
			*key |= if area * n[2] > 0.0 { CULL_BACK } else { CULL_FRONT };
		}
	}
}
