
// A conservative subset of fs on vs_props. No tinted tails, translucent
// packets, accessory cutouts or figure/equipment charts with late glass discard.
// Only these samples are safe to hide earlier colour and lighting work.
@fragment fn fs_actor_depth(i: VOut) {
	st_prepare(i);
	var c = world_texel(i);
	if (i.c.a >= 0.0 && i.kmx.y >= 0.0) { c = textureSampleLevel(tex, samp, i.uv, gs_level(i)); }
	if (i.c.a < 0.0 || i.style >= 31u || (i.style == 0u && i.uv.x >= 1040.0)) { discard; }
	if (i.c.a - floor(i.c.a + 0.5) > 0.0005 || floor(c.a * 128.0 + 0.5) < 128.0) { discard; }
}
