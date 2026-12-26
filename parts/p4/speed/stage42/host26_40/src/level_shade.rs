//! The picture's own cavity shade (post.wgsl `resolve`) darkens a pixel when one a few pixels away lies 2 to 35 cm nearer. A floor seen at
//! a slant does that by itself: the lower the calculated size, the darker every floor, but not beside a body in front of it (its pixels
//! are nearer than the band): an even light outline round the whole body, plain to see on polished floors. The distance is now taken
//! from the surface's own plane, so a flat surface never shades itself and only real corners stay. It only ever takes shade away.
//! RAC_TUNE level_shade=0 = as before (read when the programs are made).
const PLANE: (&str, &str) = (
    " var rim=0.;var shadow=0.;var detail=vec3f(0.);\n",
    " var rim=0.;var shadow=0.;var detail=vec3f(0.);let own=textureLoad(depth,p,0);let lean=vec2f(leanAt(p,vec2i(1,0),own),leanAt(p,vec2i(0,1),own));\n",
);
const NEARER: (&str, &str) = (
    "  shadow+=smoothstep(.017,.07,-dz)*(1.-smoothstep(.11,.35,-dz));\n",
    "  let even=own+dot(lean,vec2f(step))-cam.params[10].w;\n  \
     let lift=select(0.,cam.params[7].w/max(.0000001,even)-z-dz,own>0.);\n  \
     shadow+=min(smoothstep(.017,.07,-dz)*(1.-smoothstep(.11,.35,-dz)),smoothstep(.017,.07,lift));\n",
);
/// Stored depth is linear over a plane in the picture: the smaller of the two steps belongs to the pixel's own surface.
const TEXT: &str = "
fn leanAt(p:vec2i,side:vec2i,own:f32)->f32{
 let a=textureLoad(depth,p+side,0)-own;let b=own-textureLoad(depth,p-side,0);
 return select(b,a,abs(a)<abs(b));
}
";
pub(crate) fn surface(s: &mut String) {
    if !s.contains("fn resolve(") || crate::programs::geology::tuned("level_shade", 1.) < 0.5 { return }
    if [PLANE, NEARER].iter().any(|(old, _)| s.matches(old).count() != 1) { eprintln!("level shade: this program has no place for it"); return }
    for (old, new) in [PLANE, NEARER] { *s = s.replacen(old, new, 1); }
    s.push_str(TEXT);
}
