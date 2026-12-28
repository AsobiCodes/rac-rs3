//! PAL field samples. Layer the shared kit at the captured positions of
//! ammo, live actors and particle events.
use crate::{
	addrs::u32_at,
	addrs_moby as mob,
	arsenal::{ALL, Family},
};
use rac_engine::viewer::wfx::{
	current, look_coil,
	feed::{self, WfxPoint},
	look_blast, look_discharge as discharge,
	look_detail::{self, Detail, compose},
	look_energy::{self, EnergyTint},
	look_meteor,
	look_power::{self, Role},
	look_unit,
	look_wave::{self, WaveTint},
	rows::{Look, Src, WfxRow},
};

#[path = "weapon_bouncer.rs"] mod bouncer; // g48
#[path = "weapon_blasts.rs"]
mod blasts;
#[path = "weapon_contact.rs"]
mod contact;
#[path = "weapon_hits.rs"]
mod hits;
#[path = "weapon_lash.rs"]
mod lash;
#[path = "weapon_placed.rs"]
mod placed;
#[path = "weapon_holo.rs"]
mod holo;
#[path = "weapon_scatter.rs"]
mod scatter;
#[path = "weapon_shock_nitro.rs"] mod shock_nitro; // g43
#[path = "weapon_stream.rs"]
mod stream;
#[path = "weapon_tracks.rs"]
mod tracks;
#[path = "weapon_rift.rs"] mod rift; // g41
#[path = "weapon_ry3no.rs"] mod ry3no; // g44
#[path = "weapon_disc.rs"] mod disc; // g44
#[path = "weapon_agents.rs"] mod agents; // g44
#[path = "weapon_foes.rs"] mod foes;
pub(crate) use stream::Stream;
pub(crate) fn log_on() -> bool { hits::log() }

// PAL 0a9b ball query and 0237 update+0x448 chain search. The latter
// bounds decorative surface current only. Actual victims still come from the pool.
const COIL_RADIUS: f32 = 0.45;
const COIL_SEARCH: f32 = 10.;
const EJECT: u8 = 139;
const STORM_FLIGHT: u8 = 133;
const STORM_LAUNCH: u8 = 134;
const STORM_HIT: u8 = 135;

fn tint(base: u8) -> EnergyTint {
	let glow = match base {
		0x2f => [1., 0.46, 0.038],
		0x37 => [0.48, 1.0, 0.06],
		0x8f => [0.17, 0.28, 1.0],
		// [b76 WE] the whip's retail lightning is blue-white (runs b76WE_e3_0315, PS2 f14 / f16): blue, no longer the rift's purple.
		0x16 => [0.035, 0.71, 1.],
		0x10 => [0.125, 0.345, 1.],
		0x47 | 0x27 | 0x7f => [0.12, 0.64, 1.0],
		0x6f => [0.14, 1.0, 0.3],
		0x5f => [0.52, 0.085, 1.0],
		0x87 => [0.15, 1.0, 0.85],
		0x4f => [1.0, 0.19, 0.026],
		_ => [1.0, 0.37, 0.06],
	};
	EnergyTint { core: glow.map(|v| 0.68 + 0.32 * v), glow, spark: glow }
}

// All carrier looks use the shared atlas. Flight colours come from the
// emitting sprite, or the family palette when the game omits the sprite.
fn moving(f: &Family) -> Option<&'static Look> {
	if let Some(look) = ry3no::moving(f) { return Some(look); } // g44
	use rac_engine::viewer::wfx::look_trace::{Shape, flight};
	let (k, n) = (f.key, f.name);
	let t = tint(f.base);
	let w = WaveTint { core: [1.; 3], glow: [1.; 3], spark: [1.; 3] };
	let trail = |carrier, d, r, power, count| discharge::flight(carrier, d, r, power, count);
	Some(match f.base {
		0x10 => look_coil::look(n, COIL_RADIUS, None),
		0x11 => compose(&look_meteor::looks().stream, Detail::Molten),
		0x15 | 0x57 => compose(look_unit::drone(k, n, t, 0.48), if f.base == 0x15 { Detail::Turret } else { Detail::Agent }),
		0x16 => rac_engine::viewer::wfx::look_barrier::barrier(k, n, t, false),
		0x67 => rac_engine::viewer::wfx::look_holo::look(n),
		0x27 => flight(Shape::Scatter),
		0x2f => flight(Shape::Dash),
		0x37 => compose(look_wave::swirl(k, n, w, 0.14), Detail::Venom),
		0x5f if rift::enabled() => rift::look(n), // g41
		0x5f => compose(look_wave::swirl(k, n, w, 0.23), Detail::Rift),
		0x47 => compose(look_energy::arc_lit(k, n, discharge::WHITE, 3.5, 1.52), Detail::Hydra),
		0x4f => compose(look_wave::swoosh(k, n, w, 0.15), Detail::Disc),
		0x6f => flight(Shape::Needle),
		0x7f => trail(look_wave::swoosh(k, n, w, 0.24), 0.33, 3.6, 0.97, 5),
		0x87 => compose(look_wave::swirl(k, n, w, 0.29), Detail::Intake),
		0x8f => compose(look_wave::helix(k, n, w, 0.18), Detail::Morph),
		0x77 => flight(Shape::Lob),
		0x3f => flight(Shape::Motor),
		0x97 => {
			let blast = look_blast::Blast { r: 2.5, fireball: false, ground: false, smoke: 0.5 };
			let rocket = look_blast::rocket(&format!("{k}_motor"), n, look_blast::FIRE, blast, matches!(f.base, 0x3f | 0x97));
			compose(rocket, Detail::Salvo)
		}
		_ => return None,
	})
}

// PAL query radii when supplied by the actor. For point/ray weapons with
// no radial collision query, use the contact profile or the visible head
// as an artistic bound. Never give a flying rocket its eventual blast radius.
pub(crate) fn volume(tag: u8, normal: Option<[f32; 3]>) -> f32 {
    let plasma = |fallback| normal.map_or(fallback, |a| a[0].clamp(0.01, 0.60));
    match tag {
        STORM_FLIGHT | STORM_HIT => plasma(0.60),
        160..=179 => blasts::spec(ALL[(tag-160) as usize].base).map_or(0.35, |(_, b)| b.r),
        64..=83 => blasts::spec(ALL[(tag-64) as usize].base).map_or(0.35, |(_, b)| b.r),
        32..=51 | 96..=115 => {
            let base = ALL[(tag % 32) as usize].base;
            match base {
                0x10 => plasma(COIL_RADIUS),
                0x67 => normal.map_or(1.225, |[x,y,z]| x.hypot(y).min(z).max(0.12)),
                0x16 => rac_engine::viewer::shield_track::bubble().map_or(0.95, |(_, r)| r),
                0x15 | 0x57 => 0.48,
                0x5f => 0.8 * normal.map_or(1., |x| x[0].clamp(0.01, 1.)),
                0x27 if tag < 64 => 0.16,
                // Light the floor along the traced arc. No change to its beam geometry.
                0x47 if tag < 64 => 0.60,
                0x13 if normal == Some([0.; 3]) => 0.18,
                _ => hits::scale(base).unwrap_or(0.35),
            }
        }
        0..=19 => hits::scale(ALL[tag as usize].base).unwrap_or(0.32).min(0.32),
        132 => 2.,
        foes::DISC => foes::REACH,
        lash::TAG | lash::TIP | lash::HIT | contact::CHAIN => 0.45,
        lash::FLASH => 0.32,
        placed::ROUND => 0.16,
        _ => crate::fx_motion::ordnance::volume(tag),
    }
}

fn emitter(tag: u8) -> rac_engine::viewer::wfx::exposure::Emitter {
	use rac_engine::viewer::wfx::exposure::Emitter::*;
	match tag {
		0..=19 | 130 | 131 | STORM_LAUNCH | lash::FLASH => Muzzle,
		64..=83 | 132 | 160..=179 => Blast,
		32..=51 => match ALL[(tag - 32) as usize].base {
			0x97 => Salvo,
			0x3f | 0x77 | 0x13 => Motor,
			0x47 => Arc,
			0x7f => Lash,
			0x6f | 0x8f => Beam,
			0x27 => Fan,
			_ => Other,
		},
		96..=115 if ALL[(tag - 96) as usize].base == 0x7f => Lash,
		lash::TAG | lash::TIP | lash::HIT => Lash,
		140..=145 => Layer,
		_ => Other,
	}
}

pub fn rows(_: usize) -> &'static [WfxRow] {
	if !rac_engine::wfx_option::enabled() || !rac_engine::gfx::graphics().enhanced()
		|| !(0..ALL.len()).any(crate::weapon_options::enabled) {
		return &[];
	}
	static ROWS: std::sync::OnceLock<Vec<WfxRow>> = std::sync::OnceLock::new();
	ROWS.get_or_init(|| {
		rac_engine::viewer::wfx::exposure::register(volume);
		rac_engine::viewer::wfx::exposure::register_emitters(emitter);
		let mut rows = Vec::new();
		for (i, f) in ALL.iter().enumerate() {
			if tracks::storm::family(f.base) { continue; } // g42
			if f.base == 0x13 { bouncer::rows(i as u8, f.name, &mut rows); continue; } // g48
			if f.base == 0x67 { rac_engine::viewer::wfx::look_holo::register(i as u8, 32 + i as u8); }
			rows.push(WfxRow {
				src: Src::Point(i as u8),
				look: discharge::source(look_unit::muzzle(f.key, f.name, discharge::WHITE)),
				hide: false,
			});
			if let Some(look) = moving(f) {
				rows.push(WfxRow { src: Src::Point(32 + i as u8), look, hide: false });
			}
			if let Some(look) = blasts::look(i) {
				rows.push(WfxRow { src: Src::Point(blasts::TAG + i as u8), look, hide: false });
			}
			if let Some(look) = blasts::bare(i) {
				rows.push(WfxRow { src: Src::Point(blasts::BARE + i as u8), look, hide: false });
			}
			// [b76 WE] hits of the non-explosive shots; the Lava Gun's embers dropping off its stream (weapon_stream.rs `drip`).
			let end = if f.base == 0x10 {
				let tag = i as u8;
				look_coil::register(tag, 32 + tag, hits::TAG + tag);
				Some(look_coil::look(f.name, COIL_RADIUS, Some(COIL_SEARCH)))
			} else if f.base == 0x5f && rift::enabled() { Some(rift::look(f.name)) // g41
			} else if f.base == 0x11 {
				Some(look_unit::drip(&format!("{}_drip", f.key), "r3 lava drip", tint(f.base)))
			} else {
				hits::look(i)
			};
			if let Some(look) = end {
				rows.push(WfxRow { src: Src::Point(hits::TAG + i as u8), look, hide: false });
			}
		}
		rows.push(WfxRow {
			src: Src::Point(132),
			look: look_detail::flash(look_unit::pulse("wfx_ryno_pulse", "RY3NO contact", tint(0x97), 2.)),
			hide: false,
		});
		rows.push(WfxRow { src: Src::Point(contact::CHAIN), look: current::chain(), hide: false });
		rows.push(WfxRow { src: Src::Point(lash::TAG), look: rac_engine::viewer::wfx::look_lash::ribbon(), hide: false });
		stream::rows(&mut rows);
		rows.push(WfxRow { src: Src::Point(EJECT), look: look_detail::eject(), hide: false });
		rows.push(WfxRow { src: Src::Point(placed::ROUND), look: look_detail::round(), hide: false });
		crate::fx_motion::ordnance::rows(&mut rows);
		for row in &mut rows {
			let Src::Point(tag) = row.src else { continue };
			if ry3no::active(tag) { continue; } // g44
			if rac_engine::viewer::wfx::look_bouncer::active(tag) { continue; }
			if tag == hits::TAG && ALL[0].base == 0x27 {
				row.look = rac_engine::viewer::wfx::look_trace::spark_hit();
				continue;
			}
			let role = match tag {
				0..=19 | 130 | 131 | 142 => Role::Flash,
				32..=51 => match ALL[(tag - 32) as usize].base {
					0x10 => continue,
					0x5f if rift::enabled() => continue, // g41
					0x16 => Role::Field,
					0x67 => continue, // 186d supplies its own size, lamp and colour
					0x15 | 0x57 => Role::Unit,
					_ => Role::Flight,
				},
				96..=115 if ALL[(tag - 96) as usize].base == 0x10 => continue,
				96..=115 if ALL[(tag - 96) as usize].base == 0x5f && rift::enabled() => continue, // g41
				96..=115 | 129 | 143 => Role::Hit,
				EJECT | placed::ROUND | 128 | 140 | 141 | 144 | 145 => Role::Flight,
				132 => Role::Pulse,
				_ => continue,
			};
			let plasma = matches!(tag,0..=19 | 96..=115) && ALL[(tag % 32) as usize].base == 0x10;
			row.look = look_power::profile(row.look, role, plasma, false);
			if (32..=51).contains(&tag) && ALL[(tag - 32) as usize].base == 0x7f {
				row.look = current::tip(row.look);
			}
		}
		tracks::storm::rows(&mut rows); // g42
		foes::rows(&mut rows);
		rows.push(WfxRow { src: Src::Point(STORM_FLIGHT), look: current::flight("Upgraded plasma", true), hide: false });
		if let Some((i, f)) = ALL.iter().enumerate().find(|(_, f)| f.base == 0x10) {
			let base = discharge::source(look_unit::muzzle(f.key, f.name, discharge::WHITE));
			rows.push(WfxRow { src: Src::Point(STORM_LAUNCH), look: look_power::profile(base, Role::Flash, true, true), hide: false });
			if let Some(hit) = hits::look(i) {
				rows.push(WfxRow { src: Src::Point(STORM_HIT), look: look_power::profile(hit, Role::Hit, true, true), hide: false });
			}
		}
		lash::red_rows(&mut rows);
		shock_nitro::install(&mut rows); // g43
		rows
	})
}

#[derive(Clone, Copy)]
struct Frame {
	field: u64,
	level: u32,
	table: mob::Table,
	hand: u32,
	tip: [f32; 3],
	index: u8,
	base: u8,
	version: u8,
	ammo: u32,
	eject_timer: Option<u32>,
}

impl Frame {
	fn read(ram: &[u8], field: u64, level: u32, table: mob::Table) -> Option<Self> {
		let (f, version) = crate::arsenal::held(ram)?;
		let index = held_index(f.base, version)?;
		let hand = u32_at(ram, 0x1a5de0)?;
		if !active(ram, table, hand) {
			return None;
		}
		let mut tip = mob::position(ram, hand).filter(|p| tracks::valid(*p))?;
		if let Some([_, axis, _]) = mob::rows(ram, hand) {
			if (0.8..1.2).contains(&axis.iter().map(|x| x * x).sum::<f32>()) {
				for j in 0..3 {
					tip[j] -= 0.55 * axis[j];
				}
			}
		}
		let ammo = u32_at(ram, 0x1427f0 + 4 * f.base as u32)?;
		// 0311: held 1892 writes 25 to vars+34 immediately after either
		// projectile constructor (363d1c / 363d44). V5 can fire at zero ammo.
		let eject_timer = if f.base == 0x87 && mob::class_id(ram, hand) == Some(0x1892) {
			u32_at(ram, hand + 0x68).map(|p| p & 0x01ff_ffff)
				.filter(|p| *p >= 0x100000).and_then(|p| u32_at(ram, p + 0x34)).filter(|n| *n <= 25)
		} else { None };
		Some(Self { field, level, table, hand, tip, index, base: f.base, version, ammo, eject_timer })
	}

	fn follows(&self, p: &Self) -> bool {
		p.field.checked_add(1) == Some(self.field)
			&& p.level == self.level
			&& p.table.start == self.table.start
			&& p.hand == self.hand
			&& p.base == self.base
	}
}

// PAL 356f38..356fb0 uses warm colours at selectors 0/1 and blue from 2.
// Retain the M84 early-tier override for comparisons. Otherwise the live
// per-weapon choice governs every tier, including the red Enhanced sweep.
fn held_index(base: u8, version: u8) -> Option<u8> {
	if base == 0x7f && version <= 2 && rac_engine::devtune::f32("whip_retail", 0.) > 0.5 {
		return None;
	}
	index(base)
}

fn index(base: u8) -> Option<u8> {
	let i = ALL.iter().position(|f| f.base == base)?;
	crate::weapon_options::enabled(i).then_some(i as u8)
}

fn active(ram: &[u8], table: mob::Table, addr: u32) -> bool {
	(table.start..table.end).contains(&addr) && (addr - table.start) % 256 == 0 && ram.get(addr as usize + 32).is_some_and(|s| *s < 253)
}

fn point(tag: u8, id: u32, pos: [f32; 3]) -> WfxPoint {
	WfxPoint { tag, id, pos, to: None, rgb: None, normal: None }
}

// Explicit capture fixture only. Feed the same motor and one-field dome
// observations as the live tracker. No retail writes, firing, hit or ammo event.
fn capture_flyby(ram: &[u8], f: &Frame, view: &crate::addrs::View, points: &mut Vec<WfxPoint>) {
	static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	if !*ENABLED.get_or_init(|| std::env::var("RAC3_WFX_FLYBY").as_deref() == Ok("1"))
		|| !(90..=109).contains(&f.field) || !rac_engine::gfx::graphics().enhanced() || !rac_engine::wfx_option::enabled() {
		return;
	}
	let Some(i) = index(0x3f) else { return };
	let Some(hero) = mob::position(ram, f.table.start).filter(|p| tracks::valid(*p)) else { return };
	let dx = view.eye[0] - hero[0];
	let dy = view.eye[1] - hero[1];
	let d = dx.hypot(dy);
	if !d.is_finite() || d < 0.01 { return; }
	let (x, y) = (dx / d, dy / d);
	let at = |s: f32| [hero[0] + 1.7*x - s*y, hero[1] + 1.7*y + s*x, hero[2] + 1.15];
	let s = (f.field as f32 - 104.) * 0.20;
	let dome = f.field == 109;
	let mut p = point(if dome { blasts::TAG + i } else { 32 + i }, 0xf15b_0001, at(s));
	if !dome {
		p.to = Some(at(s - 0.20));
		p.rgb = Some(tint(0x3f).glow);
	}
	if hits::log() {
		eprintln!("[wfx fixture] field {} dome={dome} pos={:.3?} distance={:.3}", f.field, p.pos, s.hypot(1.7));
	}
	points.push(p);
}

// PAL 16.ram keeps the shield live after switching back to the wrench.
// The other 20 captures have a null pointer here.
fn shield(ram: &[u8], table: mob::Table) -> Option<WfxPoint> {
	let rec = u32_at(ram, 0x1dd298)?;
	if !active(ram, table, rec) || mob::class_id(ram, rec)? != 0xa5c || mob::flags(ram, rec)? != 0x4051 {
		return None;
	}
	let hero = mob::position(ram, table.start)?;
	let pos = mob::position(ram, rec).filter(|p| tracks::valid(*p))?;
	if (0..3).any(|i| !(0.0..1.5).contains(&(pos[i] - hero[i]).abs())) {
		return None;
	}
	Some(point(32 + index(0x16)?, rec, pos))
}

#[derive(Default)]
pub struct Events {
	last: Option<Frame>,
	inventory: Option<(u64, u32, u8, u32)>,
	camera: Option<crate::addrs::Addrs>,
	view: Option<feed::FlashView>,
	flash_until: Option<(u32, u8, u64)>,
	points: Vec<WfxPoint>,
	spare_stream: Option<Stream>,
	tracks: tracks::Tracks,
	bouncer: bouncer::State,
	rift: rift::State, // g41
	/// (field, the N60 timer stood at its start value).
	storm_timer: Option<(u64, bool)>,
	lash: lash::Lash,
	placed: placed::Placed,
	blasts: blasts::Blasts,
	hits: hits::Hits,
	layers: bool,
	active: bool,
	continuity: Option<(u64, u32, u32, u32)>,
	ticket: u64,
}

impl Events {
	/// Only the live hand sampled on this field can publish PAL upload locations.
	pub(crate) fn lash_descriptors(&self, field: u64) -> Option<(u32, u32)> {
		self.last.filter(|f| f.field == field && f.base == 0x7f)?;
		self.lash.descriptors
	}

	pub fn begin(&mut self, ram: &[u8], field: u64, level: u32) -> Option<Stream> {
		self.ticket = feed::generation();
		self.points.clear();
		self.view = None;
		let dead = u32_at(ram, 0x142668).is_some_and(|max| max > 0)
			&& u32_at(ram, 0x1a7430).is_some_and(|hp| hp as i32 <= 0);
		let playing = !dead && u32_at(ram, 0x1d4b48) == Some(5)
			&& !crate::omni_bind::cutscene(ram) && !crate::omni_bind::exit(ram)
			&& !crate::pause_root::paused() && !crate::menu_keys::paused();
		// Prime the inventory before the first rendered frame. A hand actor
		// can be swapped, or the renderer can start after the ammo debit.
		// Only the same held family on consecutive fields is evidence.
		let inventory = (playing && rac_engine::wfx_option::enabled() && rac_engine::gfx::graphics().enhanced())
			.then(|| crate::arsenal::held(ram)).flatten().and_then(|(f, version)| {
				held_index(f.base, version)?;
				Some((field, level, f.base, u32_at(ram, 0x1427f0 + 4 * u32::from(f.base))?))
			});
		let debit = self.inventory.zip(inventory).is_some_and(|((k,l,b,a),(_,_,base,ammo))| {
			k.checked_add(1) == Some(field) && l == level && b == base && a > ammo && a - ammo <= 8
		});
		if debit && hits::log() {
			if let (Some((_,_,_,a)), Some((_,_,base,ammo))) = (self.inventory, inventory) {
				eprintln!("[wfx fired] field {field} family {base:02x} ammo {a}->{ammo}");
			}
		}
		self.inventory = inventory;
		let table = (feed::wanted() && playing && rac_engine::wfx_option::enabled() && rac_engine::gfx::graphics().enhanced())
			.then(|| crate::omni_dyn::table(ram))
			.flatten()
			.map(|(_, t)| t);
		if let Some(t) = table {
			if let Some(tag) = index(0x16) {
				let shell = shield(ram, t).or_else(|| {
					let (centre, _) = rac_engine::viewer::shield_track::bubble()?;
					let hero = mob::position(ram, t.start)?;
					(centre.iter().zip(hero).all(|(&x, y)| (x - y).abs() < 1.6)).then(|| point(32 + tag, 0, centre))
				});
				if let Some(mut p) = shell {
					p.id = t.start;
					self.points.push(p);
				}
			}
			self.placed.sample(ram, t, field, level, &mut self.points);
			foes::sample(ram, t, &mut self.points);
		}
		self.active = table.is_some();
		self.layers = table.is_some() && crate::arsenal::held(ram).is_none_or(|(f, version)| held_index(f.base, version).is_some());
		let next = table.and_then(|t| Frame::read(ram, field, level, t));
		let prev = self.last.take().filter(|p| next.is_some_and(|n| n.follows(p)));
		let stamp = table.map(|t| (field, level, t.start, t.end));
		if stamp.is_none() || stamp != self.continuity {
			self.flash_until = None;
			self.tracks.clear();
			self.bouncer.clear();
			self.rift = rift::State::default(); // g41
			self.hits.clear();
			self.blasts = blasts::Blasts::default();
			self.lash = lash::Lash::default();
		}
		self.continuity = stamp.map(|(_, l, a, b)| (field.saturating_add(1), l, a, b));
		self.last = next;
		let eject = prev.zip(next).is_some_and(|(p,f)| {
			p.eject_timer.zip(f.eject_timer).is_some_and(|(a,b)| b >= 24 && b > a)
		});
		let shot = eject || debit && next.is_some();
		if let Some(f) = next {
			if hits::log() && prev.is_none() {
				eprintln!("[wfx hand] field {field} family {:02x} V{} ammo {}", f.base, f.version, f.ammo);
			}
			if shot {
				if hits::log() {
					let proof = if eject { "eject" } else { "ammo" };
					eprintln!("[wfx muzzle] field {field} family {:02x} V{} at {:.2?} proof {proof}", f.base, f.version, f.tip);
				}
				let mut p = point(f.index, field as u32, f.tip);
				p.rgb = match f.base { 0x67 => holo::dye(f.version), 0x13 => bouncer::dye(f.version), _ => Some(tint(f.base).glow) };
				self.points.push(p);
			}
		}
		if table.is_some() {
			self.tracks.sample(ram, next.as_ref(), prev.is_some(), shot, &mut self.points);
			if let Some(f) = next.filter(|f| f.base == 0x6f && debit) {
				tracks::flux_discharge(ram, &f, &mut self.points);
			}
			self.hits.sample(self.tracks.gone(), &mut self.points);
			if let Some(f) = next.filter(|f| f.base == 0x7f) {
				if self.lash.sample(ram, &f, shot, &mut self.points).is_some() {
					self.points.retain(|p| p.tag != 32 + f.index);
				} else {
					// Never stretch a band from last field's tip to this one
					// when the measured allocation is unavailable.
					for p in self.points.iter_mut().filter(|p| p.tag == 32 + f.index) {
						p.to = None;
					}
					if hits::log() { eprintln!("[wfx lash] field {field} missing allocation"); }
				}
			}
		}
		// After the tracks: a dome is born the field its shot leaves the list.
		if let Some(t) = table {
			self.bouncer.sample(ram, t, next.as_ref(), field, &mut self.points);
			self.blasts.sample(ram, t, level, field, &self.tracks, &mut self.points);
		}
		let f = next?;
		if shot || self.points.iter().any(|p| p.tag == f.index || p.tag == lash::TAG || f.base == 0x7f && p.tag == 32 + f.index) {
			self.flash_until = Some((f.hand, f.index, field.saturating_add(6)));
		}
		if prev.is_none() && self.camera.is_none_or(|a| !a.valid(ram)) {
			self.camera = crate::addrs::Addrs::find(ram);
		}
		let view = self.camera.as_ref().and_then(|a| crate::addrs::View::read(ram, a));
		if let Some(v) = &view { capture_flyby(ram, &f, v, &mut self.points); }
		self.view = view.map(|v| feed::FlashView {
			hydra: f.base == 0x47,
			held_tag: f.index,
			coil: f.base == 0x10 && f.version < 5,
			selector: f.version.saturating_sub(1),
			lash_edges: (f.base == 0x7f).then_some(self.lash.edges).flatten(),
			field: field as u32,
			hand: crate::fx_carriers::on().then(|| mob::position(ram, f.hand).zip(mob::rows(ram, f.hand))).flatten(),
			tip: f.tip, radius: volume(f.index, None), tan_half: v.half[1] / v.fy, aspect: v.aspect(),
			firing: self.flash_until.is_some_and(|(h, i, end)| h == f.hand && i == f.index && field <= end),
		});
		Stream::new(&f, shot, self.spare_stream.take())
	}

	pub fn finish(&mut self, field: u64, stream: Option<Stream>) {
		self.rift.finish(field, self.last, &self.tracks, stream.as_ref(), &mut self.points); // g41
		if let Some(s) = stream {
			self.tracks.coil_colour(&s, &mut self.points);
			// Bouncer uses the launch grade even inside another weapon particle cloud.
			if self.last.is_none_or(|f| f.base != 0x13) { s.append(&mut self.points); }
			self.spare_stream = Some(s);
		}
		// After stream samples, which can carry the colour of a nearby particle.
		if let Some(f) = &self.last { lash::colour_points(f, &mut self.points); }
		self.tracks.remember_colour(&self.points);
		if let Some(i) = ALL.iter().position(|f| f.base == 0x10).map(|i| i as u8) {
			for p in &mut self.points {
				if p.tag == i && self.last.is_some_and(|f| f.version >= 5) || p.tag == STORM_FLIGHT {
					let dye = p.rgb.unwrap_or(tint(0x10).glow);
					p.rgb = Some([0.11 + 0.08 * dye[0], 0.28 + 0.15 * dye[1], 1.]);
					if p.tag == i && self.last.is_some_and(|f| f.version >= 5) {
						p.tag = STORM_LAUNCH;
					}
				}
			}
		}
		feed::push_world(field as u32, &self.points, self.layers, self.active, self.view,
			self.continuity.map(|(_, l, a, b)| (l, a, b)), self.ticket);
	}
}
