
// Certified high-alpha subranges only. Keep the same colour, depth,
// MSAA rasterization and blend order as the first ordered actor round.
@fragment @early_depth_test(force)
fn fs_subject_z(i: VOut)->@location(0) vec4f {
    let c=moby_texel(i);
    let ra=moby_a(i,c);
    return vec4f(moby_rgb(i,c),ra);
}
