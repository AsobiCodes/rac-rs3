//! Which windows and tanks of R&C3's weapons show a liquid behind glass (engine `viewer::liquid`): the body's class, the part of the
//! weapon as seen in the game, and the colours. All other lit places of these weapons stay as they are.
use rac_engine::viewer::liquid::{Dress, Look, ANYWHERE};

/// Liquid Nitrogen Gun: deep blue to icy cyan, slow, with frost and mist.
static NITROGEN: Look = Look { deep: [0.0, 0.007, 0.05], body: [0.002, 0.27, 0.78], pale: [0.34, 0.86, 1.0], speed: 0.34, fine: 1.2, bubbles: 0.10, frost: 0.95, mist: 0.42, depth: 0.55, light: 1.35, shine: 1.0, own: [0.; 4] };

/// Rift Inducer: a hole in space, violet far inside, cyan clouds and threads. Rift Ripper: the same in violet.
static RIFT: Look = Look { deep: [0.022, 0.012, 0.13], body: [0.0, 0.56, 1.0], pale: [0.55, 0.95, 1.0], speed: 0.8, fine: 1.2, bubbles: 0.0, frost: 0.0, mist: 0.0, depth: 0.6, light: 1.35, shine: 0.6, own: [0., 1., 0., 0.] };
static VIOLET: Look = Look { deep: [0.022, 0.0, 0.085], body: [0.38, 0.015, 0.78], pale: [1.0, 0.62, 1.0], speed: 0.8, fine: 1.2, bubbles: 0.0, frost: 0.0, mist: 0.0, depth: 0.6, light: 1.4, shine: 1.0, own: [0., 1., 0., 0.] };
/// Qwack-O-Blitzer: clear cyan with many bubbles.
static QWACK: Look = Look { deep: [0.0, 0.03, 0.06], body: [0.0, 0.40, 0.68], pale: [0.40, 0.95, 1.0], speed: 0.5, fine: 1.6, bubbles: 0.30, frost: 0.0, mist: 0.06, depth: 0.45, light: 1.25, shine: 1.0, own: [0.; 4] };
/// Infector and Infecto-Bomb: thick yellow-green slime with cells in it.
static SLIME: Look = Look { deep: [0.012, 0.045, 0.0], body: [0.36, 0.66, 0.004], pale: [0.80, 1.0, 0.16], speed: 0.55, fine: 1.1, bubbles: 0.14, frost: 0.0, mist: 0.0, depth: 0.4, light: 0.85, shine: 0.8, own: [0., 0., 1., 0.] };
/// Lava Gun: a melt under a broken dark crust.
static LAVA: Look = Look { deep: [0.030, 0.008, 0.005], body: [0.90, 0.055, 0.002], pale: [1.0, 0.52, 0.06], speed: 0.6, fine: 1.3, bubbles: 0.0, frost: 0.0, mist: 0.0, depth: 0.4, light: 1.6, shine: 1.0, own: [1., 0., 0., 0.] };
/// Spitting Hydra and Tempest: blue plasma.
static PLASMA: Look = Look { deep: [0.013, 0.003, 0.22], body: [0.032, 0.009, 0.85], pale: [0.24, 0.32, 1.0], speed: 0.7, fine: 1.2, bubbles: 0.0, frost: 0.0, mist: 0.0, depth: 0.5, light: 0.85, shine: 0.1, own: [0., 0., 0., 1.] };

/// Annihilator and Decimator: a glowing cyan melt under cracked ice.
static ICE: Look = Look { deep: [0.0, 0.17, 0.42], body: [0.0, 0.46, 0.95], pale: [0.06, 0.74, 1.0], speed: 0.35, fine: 1.9, bubbles: 0.0, frost: 0.0, mist: 0.0, depth: 0.4, light: 0.62, shine: 0.25, own: [1., 0., 0., 1.] };

static WORN: [Dress; 11] = [
	Dress { class: 0x0c59, body: 0x565b_477a_f790_30be, look: &NITROGEN, part: [[0.08, 0.80], ANYWHERE, [-0.01, 0.75]], paint: None },
	Dress { class: 0x05c9, body: 0xfbed_f05a_5769_26bc, look: &LAVA, part: [[0.40, 0.74], ANYWHERE, [0.05, 0.58]], paint: None },
	Dress { class: 0x1c67, body: 0x27f1_66b2_9aee_84b5, look: &RIFT, part: [[0.52, 0.92], ANYWHERE, [0.49, 0.92]], paint: None },
	Dress { class: 0x186a, body: 0xf04c_e72c_d3cf_2c45, look: &VIOLET, part: [[0.16, 0.50], ANYWHERE, [0.12, 0.68]], paint: None },
	Dress { class: 0x1c63, body: 0xd718_f294_0f40_c361, look: &QWACK, part: [[0.38, 0.82], ANYWHERE, ANYWHERE], paint: None },
	Dress { class: 0x1861, body: 0xfe7f_9077_276e_2677, look: &SLIME, part: [ANYWHERE, ANYWHERE, ANYWHERE], paint: None },
	Dress { class: 0x1886, body: 0x3f24_ccad_982c_fac6, look: &SLIME, part: [ANYWHERE, ANYWHERE, ANYWHERE], paint: None },
	Dress { class: 0x184e, body: 0x5281_00e1_a68e_5a5d, look: &PLASMA, part: [ANYWHERE, ANYWHERE, ANYWHERE], paint: Some([20, 30, 200]) },
	Dress { class: 0x1b4f, body: 0x02c6_37eb_c79d_8263, look: &PLASMA, part: [ANYWHERE, ANYWHERE, ANYWHERE], paint: Some([20, 30, 200]) },
	Dress { class: 0x1864, body: 0x63c5_2bb6_51b2_750f, look: &ICE, part: [ANYWHERE, ANYWHERE, ANYWHERE], paint: None },
	Dress { class: 0x1887, body: 0xd0ff_1202_221c_3d59, look: &ICE, part: [ANYWHERE, ANYWHERE, ANYWHERE], paint: None },
];

pub fn install() {
	rac_engine::viewer::liquid::wear(&WORN);
}
