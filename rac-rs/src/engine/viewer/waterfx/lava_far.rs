//! [PC] Molten lava (`Liquid::Molten`: R&C3 maps 20, 22, 34) kept its cracks only near the camera and mirrored what stands in it as
//! sharply as water does: from where the player walks the lava sea was dark rippled water
//! The cracks now stay to the horizon, redder and less bright, and the mirror is a faint dull sheen.
//! `RAC_TUNE lava_far=0` = as before (read when the shaders are made).

pub(super) fn shade(src: &mut String) {
	if crate::devtune::f32("lava_far", 1.0) < 0.5 {
		return;
	}
	const FOLD: &str = "fn alloyFold(";
	if src.matches(FOLD).count() != 1 {
		eprintln!("liquids: lava_far: no molten skin in this text");
		return;
	}
	*src = src.replacen(FOLD, "fn alloyFoldNear(", 1);
	src.push_str(include_str!("lava_far.wgsl"));
	// Only the text with hardware reflections has these two.
	for (from, to) in [
		("select(.058,.17,metal)+select(.17,.33,metal)", "select(.058,.02,metal)+select(.17,.05,metal)"),
		("dir,select(.24,.145,metal)", "dir,select(.24,.45,metal)"),
	] {
		*src = src.replacen(from, to, 1);
	}
}
