// Same vs_p5, gradients, material coverage, studio masks and crater test as fs.
// The instance vertex always has baked alpha -2, light.w -3 and kmx.y -1.
// It cannot take the actor-only glass or tinted-tail branches. The final
// LessEqual colour draw keeps its original order, including coplanar faces.
@fragment fn fs_layers_z(i: VOut) {
	let gn = cross(dpdx(i.w), dpdy(i.w));
	st_prepare(i);
	let c = world_texel(i);
	if (c.a * i.l.y < 0.25 || i.c.a < -2.0005) { discard; }
	if (crater_hole(i.w, gn, false)) { discard; }
}
