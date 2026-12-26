//! Campaign level materials. Display labels and positions always come from the live picker.
use super::space::{Kind::*, Surface, markers::Model};
pub fn marker(id: u32) -> Option<Model> {
	let (data, slot, yaw, pitch, scale, sweep) = match id {
		// [P84 INSTALL] Made from the level's own geometry: not in the public exe (the chart shows its plain ship / station there).
		#[cfg(not(feature = "split"))]
		3 | 6 => (
			include_bytes!("../../../../parts/ui3/study/markers/ship.orb").as_slice(),
			0,
			2.10,
			0.78,
			0.98,
			0.36,
		),
		7 => (
			include_bytes!("../../../../parts/ui3/study/markers/q9.orb").as_slice(),
			1,
			-0.065,
			0.108,
			0.99,
			0.20,
		),
		#[cfg(not(feature = "split"))]
		10 => (
			include_bytes!("../../../../parts/ui3/study/markers/port.orb").as_slice(),
			2,
			0.28,
			0.43,
			0.99,
			0.38,
		),
		_ => return None,
	};
	Some(Model {
		data,
		slot,
		yaw,
		pitch,
		scale,
		sweep,
	})
}
pub fn surface(id: u32) -> Surface {
	let (kind, sea, land, air) = match id {
		1 => (World, 0x572a27, 0xd98748, 0xffbb87), // Kyzil Plateau
		2 => (World, 0x03566b, 0x74c642, 0x76fff4), // Nabla Forest
		3 | 6 => (Ship, 0x35577d, 0xf5c15d, 0x6bbaff),
		4 => (World, 0x8c4c45, 0xf9bd86, 0x84e8ff),
		5 => (World, 0x07314f, 0x329e95, 0x8dcbff),
		7 => (Station, 0x643139, 0xff9337, 0xfab64c),
		8 | 28 => (World, 0x021b39, 0x1183ac, 0x32fbff),
		9 | 29 => (World, 0x106566, 0xd36132, 0xf09465),
		10 => (Station, 0x273c6c, 0xaed8fc, 0x706fff),
		11 => (Moon, 0x233d88, 0x64bef4, 0x99bfff),
		12 => (World, 0x142447, 0x798aa9, 0x8eadee),
		13 | 23 => (Station, 0x412352, 0xe3b4ff, 0xfb87ee),
		14 => (World, 0x362b4f, 0x9f739e, 0xe6a8ff),
		16 | 26 => (World, 0x175e9f, 0x84b9b7, 0x8eeeff),
		17 => (World, 0x1d4248, 0x599547, 0x94d487),
		18 => (World, 0x92562a, 0xeebb61, 0xffdb9e),
		19 => (Asteroid, 0x4b525a, 0xb5c4bc, 0xc0ddde),
		21 => (Moon, 0x4c217a, 0xd586e9, 0xfa98ff),
		24 => (Station, 0x496e8e, 0xf9edce, 0x93d9ef),
		_ => (World, 0x342239, 0xab4939, 0xfd8b55),
	};
	let terrain = match id {
		1 | 9 | 18 | 29 => 1.,            // wind-scoured rock
		4 | 12 | 14 | 16 | 22 | 26 => 2., // city
		2 | 17 => 3.,                     // forest
		5 | 8 | 28 => 4.,                 // water
		_ => 0.,
	};
	Surface {
		kind,
		sea,
		land,
		air,
		seed: id,
		terrain,
		model: marker(id),
	}
}
