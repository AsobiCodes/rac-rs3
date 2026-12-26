//! Type 3 in the shared shop controller uses a separate inventory layout and
//! confirmation callback. Validate both before claiming its presentation.
use crate::modern2_vendor::{label, BOLTS};
use crate::nm3_hand as nh;
use crate::pause_root::rd;
use crate::vendor_native::Site;
use rac_engine::vendor_page::Facts;

pub const FIRST: u16 = 0xea92;
pub const TIERS: usize = 5;
// The remainder of the suit directory belongs to Special > Skins.
// These are preview indices, never offers at the armor vendor.
pub const SUITS: usize = 14;

pub(crate) fn equipped_tier(ram: &[u8]) -> Option<u32> {
	rd(ram, 0x1426d8).filter(|&t| t < TIERS as u32)
}

pub fn read(ram: &[u8], s: Site) -> Option<Facts> {
	let h = s.handler;
	let r = |a| rd(ram, a).unwrap_or_default();
	if h < 0x2660 || r(h-0x58) != r(h-0x12c) || r(h-0x50)>>26 != 3 || nh::jal_of(&r, h-0x50) != h-0xb30
		|| r(h-0xa2c) != 0xac830084 || r(h-0x9f4) != 0x8c430148 || r(h-0x25cc) != 0x3413ea92 {
		return None;
	}
	let prices = nh::hi_lo(&r, h-0x262c, h-0x2614);
	let a = s.base;
	let count = rd(ram,a+0x740)? as usize;
	let sel = rd(ram,a+0x80)? as usize;
	let phase = rd(ram,a+0x84)?;
	let bank = rd(ram,s.bank)?;
	let n = rd(ram,s.len)?;
	if count >= TIERS || sel >= count.max(1) || phase > 3 || n > 16384 || bank > 0x1fc0000
		|| !(0x100000..0x400000).contains(&prices) { return None; }
	let mut f = Facts { count, sel, armor: true, bolts: rd(ram,BOLTS)? as i32, confirm: phase == 2, ..Facts::default() };
	for i in 0..count.max(1) {
		// When nothing is for sale, the game previews the equipped suit.
		let tier = if count == 0 {
			if phase != 0 { return None; }
			f.empty = label(ram,bank,n,0x4ac);
			equipped_tier(ram)?
		} else {
			let row = a + 0x140 + i as u32 * 16;
			let tier = rd(ram,row+8)?;
			let cost = rd(ram,row+4)?;
			if tier == 0 || tier >= TIERS as u32 || rd(ram,row)? != u32::from(FIRST)+tier
				|| cost == 0 || rd(ram,prices+tier*4)? != cost { return None; }
			if crate::orbit::enabled() {f.prices.push(Some(cost));}
            if i == sel { f.cost = cost; }
			tier
		};
		if tier >= TIERS as u32 { return None; }
		let model = Some(FIRST + tier as u16);
		let name = label(ram,bank,n,0x13ec+tier);
		if i == sel {
			f.model = model;
			f.name = name.clone();
			f.desc = label(ram,bank,n,0x1512+tier);
		}
		if count > 0 { f.models.push(model); f.names.push(name); }
	}
	Some(f)
}

#[test]
fn local_armor_stock_and_price_validation() {
	let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../b48/q11.ram");
	let Ok(mut ram) = std::fs::read(path) else { return };
	let site = crate::vendor_native::discover(&ram).unwrap();
	let offer = |bytes: &[u8]| crate::modern2_vendor::read(bytes,site);
	let f = offer(&ram).unwrap();
	assert!(f.armor && f.count == 0 && !f.can_buy());
	assert_eq!(f.model, Some(FIRST+1));
	assert!(f.name.contains("Magnaplate") && f.desc.contains("33"));
	let a = site.base as usize;
	for (offset, value) in [(0x740,1u32),(0x140,0xea93),(0x144,10000),(0x148,1),(0x84,2)] {
		ram[a+offset..a+offset+4].copy_from_slice(&value.to_le_bytes());
	}
	let f = offer(&ram).unwrap();
	assert!(f.confirm && f.cost == 10000 && f.models == [f.model]);
	ram[a+0x144] ^= 1;
	assert!(offer(&ram).is_none());
}
