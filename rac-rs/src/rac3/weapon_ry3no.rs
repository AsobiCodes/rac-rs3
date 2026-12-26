//! SCES-52456. Register live accents separately from the existing impact rows.
use super::{ALL, Family, Look, WfxPoint, hits, mob, tint, u32_at};
use rac_engine::viewer::wfx::{look_power::tune, look_ry3no::{self, Paint}};

pub(super) fn moving(f: &Family) -> Option<&'static Look> {
	let (paint, flag, guard) = match f.base {
		0x97 => (Paint::Motor, "wfx_ryno_paint", "wfx_ryno_suppress"),
		0x4f => (Paint::Disc, "wfx_disc_paint", "wfx_disc_suppress"),
		0x57 => (Paint::Agent, "wfx_agents_paint", "wfx_agents_suppress"),
		_ => return None,
	};
	if tune(flag, 1.) < 0.5 { return None; }
	let i = ALL.iter().position(|family| family.base == f.base)? as u8;
	let mut tags = vec![i, 32+i, 64+i, hits::TAG+i];
	if f.base == 0x97 { tags.push(132); }
	if f.base == 0x57 { tags.push(super::placed::ROUND); }
	// G33 9003 F109, 14 and 17 px cards at 8.93–9.39 m depth
	// with f = 768.049 px. These are caps on the light, not collision.
	let bounds = match paint {
		Paint::Motor => [0.17, 0.20],
		Paint::Agent => [super::agents::LIFT, 0.],
		Paint::Disc => [0.; 2],
	};
	Some(look_ry3no::register(paint, f.name, &tags, guard, bounds))
}

pub(super) fn active(tag: u8) -> bool { look_ry3no::active(tag) }

// formats/mobies.rs + scene_draw::sphere. The header's scale cancels.
// Visual extent only. Neither missile line test authorizes a flight blast.
pub(super) fn radius(ram: &[u8], rec: u32) -> Option<f32> {
	let h = mob::class_header(ram, rec)?;
	let r = f32::from_bits(u32_at(ram, h + 0x3c)?) * mob::scale(ram, rec)? / 1024.;
	(r.is_finite() && r > 0.).then_some(r)
}

// A chromatic tint belongs to this live actor. White leaves the launch dye
// alone. Stream samples take precedence only for the same family and level.
pub(super) fn dye(ram: &[u8], rec: u32, base: u8, version: u8, prev: Option<[f32; 3]>) -> [f32; 3] {
	let family = ALL.iter().find(|f| f.base == base);
	let record = family.and_then(|f| f.records.get(version.wrapping_sub(1) as usize)).copied().unwrap_or(0);
	let fallback = prev.unwrap_or_else(|| tint(base).glow);
	if record == 0 { return fallback; }
	let Some(word) = mob::tint(ram, rec) else { return fallback };
	let [r,g,b,_] = word.to_le_bytes();
	let peak = r.max(g).max(b);
	if peak < 8 || r.min(g).min(b) as f32 >= 0.88 * peak as f32 { return fallback; }
	[r,g,b].map(|v| v as f32 / peak as f32)
}

pub(super) fn flight(ram: &[u8], key: (u32,u32,u16), version: u8, p: &mut WfxPoint) {
	if !active(p.tag) { return; }
	let (rec, _, class) = key;
	let base = match class {
		0x1873 | 0x1dce => 0x97,
		0x1867 => 0x4f,
		_ => return,
	};
	p.rgb = Some(dye(ram, rec, base, version, p.rgb));
	p.normal = radius(ram, rec).and_then(|r| {
		if class == 0x1867 { super::disc::axes(ram, rec, r) } else { Some([r,0.,0.]) }
	});
	if hits::log() {
		eprintln!("[wfx paint] {class:04x} rec {rec:08x} id {} V{version} pos {:?} bounds {:?} tint {:?}", p.id,p.pos,p.normal,p.rgb);
	}
}
