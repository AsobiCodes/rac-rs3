//! Ship hulls and hinged doors which move independently of the level
//! collision. The follow view is adjusted only for these opaque objects.
use super::{Tracker,View};
use crate::scene::MobyRec;
use rac_engine::camera_obstacles::{Hull,Sight};

pub(super) fn scripted(level:u32,view:&mut View,reach:f32)->bool {
	if reach<=0. {return false;}
	let Some(world)=crate::cam3_hand::terrain_for(level as usize) else{return false;};
	let ahead=view.basis.map(|r|r[2]);
	let Some(eye)=rac_engine::camera_obstacles::near_wall(&world,view.eye,ahead,view.basis.map(|r|r[0]),reach) else{return false;};
	view.eye=eye;
	true
}

impl Tracker {
	pub(super) fn unobstructed(&mut self,ram:&[u8],field:u64,v:&View,list:&mut [MobyRec])->Option<[f32;3]> {
		if crate::cam3_hand::seen_block(field).is_none() || crate::scenery::view().is_some() {return None;}
		let mut focus=crate::mouse_turn::vec3(ram,0x1a4c60)?;
		let up=crate::mouse_turn::vec3(ram,0x1a4c00)?;
		if up[2]<0.95 {return None;}
		focus[2]+=0.94;
		let mut probe=Sight::new(v.eye,v.basis.map(|r|r[2]),v.basis.map(|r|r[0]),up,focus)?;
		for a in list {
			if a.additive || !probe.nearby(a.pos,9.5) {continue;}
			// The tracking light can swing through the camera in less than a
			// second. Fade its body only for a broad near-field interception.
			// The sweep and the player's view direction remain continuous.
			let lamp = (a.pos[0]-v.eye[0]).abs()<4.5 && (a.pos[1]-v.eye[1]).abs()<4.5 &&
				(a.pos[2]-v.eye[2]).abs()<3.2 &&
				crate::addrs_moby::class_id(ram, a.addr)==Some(0x19cb);
			// Bit 15 means a detached piece without the base, even if an
			// intact unit of the same model family also exists on screen.
			if lamp || (crate::moby_parts::split(a.class).1.is_some() &&
				ram.get(a.addr as usize+0x7d).is_some_and(|mask|mask & 0x80 != 0)) {
				if a.alpha<=26 {continue;}
				let Some(r)=self.mobies.classes.iter().find(|c|c.hdr==a.class) else{continue;};
				let part=Hull{model:&r.class,joints:a.pose.as_ref().map(|j|j.as_slice()),
					origin:a.pos,axes:a.rows,draw_scale:a.scale};
				a.alpha=a.alpha.min(probe.debris_alpha(part,&mut self.clearance.vertices));
				continue;
			}
			if a.alpha<112 {continue;}
			match crate::addrs_moby::class_id(ram,a.addr) {
                Some(0xd54 | 0x191f | 0x1920) => {}
                // Small round scenery needs clearance only against the lens.
                Some(0x477) if a.pos.iter().zip(v.eye).all(|(p,e)| (*p-e).abs()<1.25) => {}
                _ => continue,
            }
			let Some(r)=self.mobies.classes.iter().find(|c|c.hdr==a.class) else{continue;};
			probe.consider(Hull{model:&r.class,joints:a.pose.as_ref().map(|j|j.as_slice()),
				origin:a.pos,axes:a.rows,draw_scale:a.scale},&mut self.clearance.vertices);
		}
		self.clearance.finish(field,self.level,probe)
	}
}
