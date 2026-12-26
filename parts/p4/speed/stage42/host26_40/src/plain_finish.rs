//! The workshop finish of `finish.wgsl` lays one generic plate (rivets, lines, verdigris) or its salt and wear over a page's own picture.
//! Where the picture has rivets and joints itself, both show, shifted against each other, and the page comes out dark grey metal beside
//! pages with the same picture in the disc's light colour. The picture alone counts now, as on the PS2: plates (81, 82) and wear (83) go,
//! brickwork (84) and the impact page (85) stay. RAC_TUNE hand_finish=1 = as before (read when the programs are made).
const AT: (&str, &str) = ("pages[slot].info.w<= -81. && pages[slot].info.w>= -85.", "pages[slot].info.w<= -84. && pages[slot].info.w>= -85.");
pub(crate) fn surface(s: &mut String) {
    if crate::programs::geology::tuned("hand_finish", 0.) > 0.5 { return }
    if s.matches(AT.0).count() == 1 { *s = s.replacen(AT.0, AT.1, 1); }
}
