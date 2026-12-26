//! The marker backdrop can extend outside the map scissor. The game centers
//! its caption in the whole backdrop. Give its existing word wrapper the
//! visible interval before it constructs the text box on the caller's stack.
use super::{Content, Site, View, facts, nh, rd};
use ee_oracle::cpu::Cpu;

fn formatter(ram:&[u8], site:Site) -> Option<(u32,u32)> {
	let r = |a| rd(ram,a).unwrap_or_default();
	if r(site.draw+0x5f0)>>26!=3 { return None; }
	let d = nh::jal_of(&r,site.draw+0x5f0);
	// Marker table stride, width, left + width, caption index, destination,
	// center computation and all three horizontal stores must agree.
	if !(0x100000..0x1800000).contains(&d) || r(d+0xd70)!=0x9462000e || r(d+0xd80)!=0x0006ac03
		|| r(d+0xe24)!=0x02958021 || r(d+0xe48)!=0x8fa40080 || r(d+0xe4c)>>26!=3
		|| r(d+0xe50)!=0x03a0282d || r(d+0xe64)!=0x00151fc2 || r(d+0xe6c)!=0x02a31821
		|| r(d+0xe74)!=0x00031843 || r(d+0xe7c)!=0x02831821 || r(d+0xe9c)!=0xa7b00056
		|| r(d+0xea4)!=0xa7a30058 || r(d+0xebc)!=0xa7b40054 || r(d+0xec4)!=0x26d60028 { return None; }
	let f = nh::jal_of(&r,d+0xe4c);
	if !(0x100000..0x1800000).contains(&f) || r(f+4)!=0x24030028 || r(f+0x20)!=0x02631818
		|| r(f+0x30)!=0x8c820020 || r(f+0x3c)!=0x8464000a
		|| nh::hi_lo(&r,f+0x18,f+0x28)!=nh::hi_lo(&r,d+0x50,d+0x54) { return None; }
	Some((f,d+0xe54))
}

pub(in crate::story_menu) fn install(c:&mut Cpu,site:Site) {
	if let Some((at,_)) = formatter(&c.mem.ram,site) {
		nh::install(c,at,"rc3_map_caption",hand);
	}
}

fn visible(left:i32,right:i32,width:i32,x:i32,end:i32) -> Option<(i32,i32)> {
	if width<=0 || width>end.checked_sub(x)? || right.checked_sub(left)?!=width { return None; }
	let bounds = (left.max(x),right.min(end));
	// Don't pull departing or offscreen captions back across the player's
	// marker while panning. A two-line caption needs at least half the box.
	(bounds!=(left,right) && bounds.1.checked_sub(bounds.0)?>=width/2+width%2).then_some(bounds)
}

fn adjust(c:&mut Cpu,view:&View) {
	let Content::Map(data) = &view.content else { return };
	if formatter(&c.mem.ram,view.site)!=Some((c.pc,c.g(31) as u32)) || c.g(28) as u32!=view.site.gp
		|| facts::active(&c.mem.ram,view.site).is_none() { return; }
	let [left,right,width] = [20,16,21].map(|i|c.g(i) as i32);
	// C153 [C] Only a live caption reaching this formatter may reflow.
	// Use this draw's scissor during a map switch or zoom. The flags, icon,
	// box, mission 16 and projected offsets remain entirely PAL-owned.
	let mut bounds = data.window;
	if crate::orbit_c13::enabled() {
		let ram = &c.mem.ram;
		let map = c.g(23) as u32;
		if (0x100000..0x400000).contains(&map) && rd(ram,map+0x410)==Some(3) {
			let Some((_,_,window)) = super::selection(ram,view.site) else {return};
			let index = c.g(4) as u32;
			if index >= 256 || rd(ram,map+0x414)!=Some(3) {return}
			let Some(table) = rd(ram,map+0x20).filter(|p|(0x100000..0x1ff0000).contains(p)) else {return};
			let rec = table+40*index;
			let id = rd(ram,rec+8).unwrap_or_default()>>16;
			if (0x1864..=0x1869).contains(&id) {
				let mission = rd(ram,rec).unwrap_or_default()>>16;
				if mission != (if id==0x1864 {16} else {0xffff})
					|| rd(ram,rec+0x24)!=Some(1) || rd(ram,rec+4).unwrap_or_default()&16==0
					|| rd(ram,rec+12).map(|w|(w>>16) as i32)!=Some(width)
					|| facts::label_ptr(ram,view.site,id).is_none() {return}
				bounds = window;
			}
		}
	}
	let [x,_,end,..] = bounds;
	if let Some((l,r)) = visible(left,right,width,x as i32,end as i32) {
		c.s(20,l as u64);
		c.s(16,r as u64);
		c.s(21,(r-l) as u64);
	}
}

fn hand(c:&mut Cpu) -> bool {
	if !super::super::map_active() { return false; }
	let guard = super::super::STATE.lock().unwrap();
	if let Some(view) = guard.as_ref().and_then(|s|s.frames.back()).and_then(|(_,v)|v.as_ref()) {
		adjust(c,view);
	}
	false // Always run the original formatter, including localized substitutions.
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::story_menu::{route, tests::captured};

	#[test]
	fn only_partial_captions_can_reflow() {
		assert_eq!(visible(-11,121,132,48,463),Some((48,121)));
		assert_eq!(visible(389,521,132,48,463),Some((389,463)));
		assert_eq!(visible(125,225,100,48,463),None);
		assert_eq!(visible(440,572,132,48,463),None);
		assert_eq!(visible(-11,121,131,48,463),None);
	}

	#[test]
	fn private_map_caption_uses_original_localized_box() {
		let Some((ram,mut s,top,root)) = captured("tour49_locator").or_else(||captured("locator49")) else { return };
		let view = route(&mut s,&ram,top,root,|_|false).unwrap();
		let (at,ret) = formatter(&ram,view.site).unwrap();
		let d = ret-0xe54;
		let map = nh::hi_lo(&|a|rd(&ram,a).unwrap(),d+0x50,d+0x54);
		let row = rd(&ram,map+0x20).unwrap()+10*40;
		let key = rd(&ram,row+8).unwrap()>>16;
		assert_eq!(facts::label(&ram,view.site,key).as_deref(),Some("Play Vid-Comic"));
		let width = rd(&ram,row+12).unwrap()>>16;
		assert_eq!(width,132);
		let mut c = Cpu::new(ee_oracle::mem::Mem::new());
		c.mem.ram.copy_from_slice(&ram);
		c.pc = at;
		c.s(28,view.site.gp as u64);
		c.s(20,(-11i64) as u64);
		c.s(16,121);
		c.s(21,width as u64);
		adjust(&mut c,&view);
		assert_eq!(c.g(20) as i32,-11,"unrelated caller");
		c.s(31,ret as u64);
		adjust(&mut c,&view);
		assert_eq!((c.g(20),c.g(16),c.g(21)),(48,121,73));
	}
}
