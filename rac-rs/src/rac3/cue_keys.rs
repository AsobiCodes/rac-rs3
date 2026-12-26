//! Image prompts (including the two scrolling rows in Talk to the Monsters).
//! The game draws these widgets independently of its text lookup. Pair them
//! with their submitted picture. Never move a cue to the newest game tick.

use crate::{kbm_prompts as keys, menu_sites, pause_root::rd};
use rac_engine::ui::{kit::{Scale, skin2}, prim::{Align, Border, FontRole, Prim, Rect, Rgba}};
use rac_engine::viewer::{Gpu, targets::{RETAIL_HD_TEX, RETAIL_OV_TEX}};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug)]
struct Cue {
	bit: u16,
	x: f32, y: f32,
	w: f32, h: f32,
	alpha: f32,
}

fn direction(angle: f32) -> Option<u16> {
	use std::f32::consts::{FRAC_PI_2, PI};
	if !angle.is_finite() { return None; }
	let a = (angle+PI).rem_euclid(2.*PI)-PI;
	if a.abs() < 0.03 { Some(0x1000) }
	else if (a.abs()-PI).abs() < 0.03 { Some(0x4000) }
	else if (a-FRAC_PI_2).abs() < 0.03 { Some(0x8000) }
	else if (a+FRAC_PI_2).abs() < 0.03 { Some(0x2000) }
	else { None }
}

fn read_widget(id:u32, b:&[u8]) -> Option<Cue> {
	if rd(b,0)? != 1 || rd(b,12)? & 1 == 0 { return None; }
	let f = |a| rd(b,a).map(f32::from_bits);
	// Each row has up to 17 notes. The next 17 ids are copies used as shadows.
	let note = matches!(id, 0x120000..=0x120010 | 0x120044..=0x120054);
	if id>>16 == 0x12 && !note { return None; }
	let bit = match rd(b,0x48)? {
		0xed27 => 0x20, 0xed28 => 0x80, 0xed29 => 0x10, 0xed2a => 0x40,
		// Elsewhere arrows also mean scrolling and navigation.
		0xed2b if note => direction(f(0x2c)?)?,
		_ => return None,
	};
	let alpha = rd(b,0x38)? >> 24;
	let (x,y,w,h) = (f(16)?,f(20)?,f(24)?,f(28)?);
	if alpha == 0 || ![x,y].into_iter().all(|v| (0.0..=1.0).contains(&v))
		|| ![w,h].into_iter().all(|v| (0.006..=0.12).contains(&v)) { return None; }
	Some(Cue { bit,x,y,w,h,alpha:alpha.min(128) as f32 / 128. })
}

fn read(ram:&[u8], root:u32) -> Vec<Cue> {
	let Some(entries) = menu_sites::active_entries(ram,root) else { return vec![] };
	entries.chunks_exact(8).filter_map(|e| {
		let p = rd(e,4)? as usize;
		if !(0x100000..0x2000000).contains(&p) { return None; }
		read_widget(rd(e,0)?, ram.get(p..p+0x50)?)
	}).take(64).collect()
}

const KEEP: usize = 16;
type Frame = Option<(u64,Arc<[Cue]>)>;
static RING: Mutex<[Frame; KEEP]> = Mutex::new([const { None }; KEEP]);

pub fn field(ram:&[u8], field:u64, root:u32, visible:bool) {
	let value = if visible && keys::keyboard() {
		let cues = read(ram,root);
		(!cues.is_empty()).then(|| (field,Arc::from(cues)))
	} else { None };
	let mut slots = RING.lock().unwrap_or_else(|e| e.into_inner());
	if rac_engine::serve::first(field) == 0 { slots.fill(None); }
	slots[field as usize % KEEP] = value;
}

fn for_picture(slots:&[Frame;KEEP], pic:u64) -> Option<Arc<[Cue]>> {
	let want = pic.checked_sub(1)?;
	let (field, cues) = slots[want as usize % KEEP].as_ref()?;
	(*field == want).then(|| cues.clone())
}

// The HD HUD can be split into four differently scaled rectangles. Use the
// actual UV interval of the primitive, including a moved/letterboxed HUD.
fn place(c:Cue, q:&rac_engine::overlay::Quad, scale:Scale) -> Option<Rect> {
	let [u,v,r,b] = q.uv;
	if !(u..r).contains(&c.x) || !(v..b).contains(&c.y) { return None; }
	let [x,y,w,h] = q.rect;
	let (dw,dh) = (w/(r-u),h/(b-v));
	let (l,t) = scale.to_design(x+(c.x-c.w*0.5-u)*dw,y+(c.y-c.h*0.5-v)*dh);
	let (r,b) = scale.to_design(x+(c.x+c.w*0.5-u)*dw,y+(c.y+c.h*0.5-v)*dh);
	Some(Rect::new(l,t,r-l,b-t))
}

fn paint(out:&mut Vec<Prim>, rect:Rect, key:&str, alpha:f32) {
	let h = rect.h * 1.16;
	let w = (h * (0.50 * key.chars().count() as f32 + 0.36)).clamp(rect.w*1.05, rect.w*1.94);
	let cap = Rect::new(rect.cx()-w/2.,rect.cy()-h/2.,w,h);
	let border = Border { width:(h/19.).max(1.), colour:Rgba::rgb(0xffda82).tint(alpha) };
	out.push(Prim::RRect { rect:cap, radius:h*0.17, fill:Rgba::rgb(0x091b29).tint(alpha.sqrt()), border:Some(border) });
	skin2::text(out,cap.cx(),cap.cy(),FontRole::SemiBold,h*0.67,Rgba::rgb(0xfff6df).tint(alpha),
		Align::Center,w-h*0.22,0.,key);
}

pub fn show(g:&mut Gpu,pic:u64) {
	if !keys::keyboard() || crate::debug_keys::hidden() { return; }
	let Some(cues) = for_picture(&RING.lock().unwrap_or_else(|e| e.into_inner()),pic) else { return };
	let (w,h) = g.win_size();
	let scale = Scale::fit(w,h);
	let mut out = Vec::with_capacity(cues.len()*2);
	for &c in cues.iter() {
		let rect = [RETAIL_HD_TEX,RETAIL_OV_TEX].into_iter().find_map(|tex|
			g.hud.iter().filter(|q| q.tex == tex).find_map(|q| place(c,q,scale)));
		if let Some(rect) = rect {
			paint(&mut out,rect,&keys::live_name(c.bit),c.alpha);
		}
	}
	if !out.is_empty() {
		if crate::pause_root::draw::enabled() && crate::orbit_passage::queued(pic) {
			g.ui_gpu.append_world_hud(out);
		} else {
			g.ui_gpu.set_scene(out);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::f32::consts::{PI,FRAC_PI_2};

	#[test]
	fn only_the_four_dpad_angles_are_inputs() {
		for (a,bit) in [(0.,0x1000),(PI,0x4000),(-PI,0x4000),(FRAC_PI_2,0x8000),(-FRAC_PI_2,0x2000)] {
			assert_eq!(direction(a),Some(bit));
		}
		assert_eq!(direction(0.7),None);
		assert_eq!(direction(f32::NAN),None);
	}

	#[test]
	fn skip_feedback_icons_shadows_and_unrelated_arrows() {
		let mut b = [0u8;0x50];
		let stamp = |b:&mut [u8], off:usize, value:u32| b[off..off+4].copy_from_slice(&value.to_le_bytes());
		for (i,v) in [(0,1),(12,1),(16,0.6f32.to_bits()),(20,0.8f32.to_bits()),(24,0.035f32.to_bits()),
			(28,0.035f32.to_bits()),(0x38,0x80808080)] { stamp(&mut b,i,v); }
		for (tex,bit) in [(0xed27,0x20),(0xed28,0x80),(0xed29,0x10),(0xed2a,0x40),(0xed2b,0x1000)] {
			stamp(&mut b,0x48,tex);
			assert_eq!(read_widget(0x120044,&b).unwrap().bit,bit);
			assert!(read_widget(0x120055,&b).is_none());
			assert_eq!(read_widget(0x010012,&b).is_some(),tex != 0xed2b);
		}
		for bad in [0xed26,0xed44,0xed45] {
			stamp(&mut b,0x48,bad);
			assert!(read_widget(0x120000,&b).is_none());
		}
		stamp(&mut b,0x48,0xed27);
		stamp(&mut b,16,f32::NAN.to_bits());
		assert!(read_widget(0x120000,&b).is_none());
	}

	#[test]
	fn no_old_key_after_dropped_frames_or_exit() {
		let mut slots:[Frame;KEEP] = Default::default();
		slots[2] = Some((2,Arc::from([])));
		assert!(for_picture(&slots,3).is_some());
		for pic in [0,1,2,4,3+KEEP as u64] { assert!(for_picture(&slots,pic).is_none()); }
	}

	#[test]
	fn aquatos_talk_track_and_exit_when_available() {
		for (slot,n) in [(28,1),(29,8),(30,0)] {
			let Some(ram) = crate::states::player_ram(slot) else { continue };
			let mut finder = crate::pause_root::Finder::default();
			finder.up(&ram,0,1);
			let mut cues = read(&ram,finder.handler());
			assert_eq!(cues.len(),n,"save {slot} handler {:x}",finder.handler());
			if slot == 29 {
				cues.sort_by(|l,r| l.y.total_cmp(&r.y).then(l.x.total_cmp(&r.x)));
				assert_eq!(cues.iter().map(|c| c.bit).collect::<Vec<_>>(),
					[0x1000,0x4000,0x20,0x1000,0x4000,0x80,0x8000,0x10]);
				let q = rac_engine::overlay::Quad { tex:RETAIL_OV_TEX,rect:[0.,0.,1280.,720.],uv:[0.,0.,1.,1.],colour:[1.;4],angle:0.,corners:None };
				let mut out = vec![];
				for c in cues {
					let box_ = place(c,&q,Scale::fit(1280,720)).unwrap();
					assert!(box_.w > 30. && box_.h > 20.);
					paint(&mut out,box_,"Space",c.alpha);
				}
				assert_eq!(out.len(),16);
			}
		}
	}
}
