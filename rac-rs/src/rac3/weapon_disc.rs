use super::mob;

// 1867, owner vars+174. The two 1 m PAL queries at 377018/0cc
// cap the rim. Use the actual smaller model sphere whenever present.
pub(super) fn axes(ram: &[u8], rec: u32, radius: f32) -> Option<[f32;3]> {
	let [x,y,_] = mob::rows(ram, rec)?;
	rac_engine::viewer::wfx::look_ry3no::axes(radius.min(1.), x, y)
}
