//! PAL achievement badges. The HUD, unlock notices and both modern menus
//! use the same artwork in detector order.
use rac_engine::achievements::{icons, IconSet};

const BASE: u32 = 0x6000;
pub fn id(i: usize) -> u32 {
	BASE + i as u32
}

macro_rules! badges {
	($($id:literal),+ $(,)?) => {
		#[cfg(test)]
		const NAMES: &[&str] = &[$($id),+];
		static PNG: [&[u8]; crate::ach::DEFS.len()] = [
			$(include_bytes!(concat!("../../assets/achievements_rc3/", $id, ".png"))),+
		];
	};
}

badges!(
	"galactic_hero",
	"florana",
	"phoenix",
	"marcadia",
	"daxx",
	"arena",
	"space_tourist",
	"galaxy_hopper",
	"across_galaxy",
	"qwark_fan",
	"comic_reader",
	"comic_collector",
	"first_weapon",
	"armed_teeth",
	"arms_dealer",
	"full_arsenal",
	"level_up",
	"upgrade_spree",
	"veteran_weapon",
	"pocket_change",
	"bolt_bag",
	"bolt_vault",
	"bolt_tycoon",
	"lava_halls",
	"space_battle",
	"storm_city",
	"swamp",
	"club",
	"metropolis",
	"first_stops",
	"water_tour",
	"night_tour",
	"triple",
	"veteran_team",
	"versatile",
);

pub static SET: IconSet = IconSet {
	size: 128,
	png: &PNG,
	hidden: include_bytes!("../../assets/achievements_rc3/hidden.png"),
};

/// Register only on the first visit. A group of cards costs a single upload.
/// The pack's atlas also holds mission thumbnails and Quick Select.
pub fn register() {
	static ONCE: std::sync::Once = std::sync::Once::new();
	ONCE.call_once(|| {
		let art = icons::page_pictures(&SET, id).into_iter().map(|(key, w, h, rgba)| (key, (w, h, rgba)));
		crate::icons::put_models(art.collect());
	});
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn names_and_badges_match_on_both_surfaces() {
		let names: Vec<_> = crate::ach::DEFS.iter().map(|d| d.id).collect();
		assert_eq!(NAMES, names.as_slice());
		let atlas = icons::build(&SET, names.len()).unwrap();
		assert!(!atlas.rgba.is_empty());
		let cards = icons::page_pictures(&SET, id);
		assert_eq!(cards.len(), names.len());
		for (i, (key, w, h, data)) in cards.iter().enumerate() {
			assert_eq!((*key, *w, *h), (id(i), 128, 128));
			assert!(data.chunks_exact(4).any(|p| p[3] > 0 && p[..3].iter().any(|&v| v > 200)));
			assert!(cards[..i].iter().all(|other| other.3 != *data));
		}
	}
}
