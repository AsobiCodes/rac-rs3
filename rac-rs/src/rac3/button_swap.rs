//! [PC] [b28 P7] Button Swap (OpenRAC 1.42; the option key `buttonswap=on`, default off): Cross and Circle trade places on the pad
//! bits before the game sees them (game.rs, right after the pad of the field is merged), so the retail menus, the PC pages (they
//! read that same pad, modern_open `page_pad`) and the game's actions all follow. Square / Triangle / sticks are untouched.
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::input::{P_CIRCLE, P_CROSS};

pub const KEY: &str = "buttonswap";

/// The option is on.
pub fn on(o: &PcOptions) -> bool {
	o.extra_get(KEY).is_some_and(|v| v.trim().eq_ignore_ascii_case("on"))
}

/// Cross and Circle exchanged in `b` when `enabled`.
pub fn swap(b: u16, enabled: bool) -> u16 {
	if !enabled {
		return b;
	}
	let (x, o) = (b & P_CROSS != 0, b & P_CIRCLE != 0);
	(b & !(P_CROSS | P_CIRCLE)) | if x { P_CIRCLE } else { 0 } | if o { P_CROSS } else { 0 }
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn exchanges_cross_and_circle_only() {
		assert_eq!(swap(P_CROSS, true), P_CIRCLE);
		assert_eq!(swap(P_CIRCLE | 0x8000, true), P_CROSS | 0x8000);
		assert_eq!(swap(P_CROSS | P_CIRCLE | 0x10, true), P_CROSS | P_CIRCLE | 0x10);
		assert_eq!(swap(P_CROSS, false), P_CROSS);
	}

	#[test]
	fn option_key_default_off() {
		assert!(!on(&PcOptions::parse("")));
		assert!(on(&PcOptions::parse("buttonswap=on\n")));
	}
}
