//! Isolated material photography with Director. Read scenery directly from the
//! player's disc, including maps with no single-player entry. The running game
//! supplies only the timing and camera. Never execute another level's overlay.
use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub struct View {
	pub level: usize,
	pub chunk: usize,
}
pub fn view() -> Option<View> {
	static CHOICE: OnceLock<Option<View>>=OnceLock::new();
	*CHOICE.get_or_init(||{
		let arg=std::env::var("RAC3_STUDIO_VIEW").ok()?;
		if std::env::var("RAC_TEST_WINDOW").as_deref()!=Ok("hidden")
			|| std::env::var("RAC3_NOSOUND").as_deref()!=Ok("1")
			|| std::env::var_os("RAC3_CAPTURE_FIELDS").is_none()
			|| std::env::var_os("RAC3_FREECAM").is_none() {
			return None;
		}
		let (map,sub)=arg.split_once(':').unwrap_or((&arg,"0"));
		let level=map.parse().ok()?;
		let chunk=sub.parse().ok()?;
		if !matches!(level,1..=14|16..=24|26..=36|40..=55) || chunk>2{return None;}
		eprintln!("studio: scenery only, disc map {level} chunk {chunk}, no game actors");
		Some(View{level,chunk})
	})
}

