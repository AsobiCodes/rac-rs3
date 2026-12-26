use super::*;

fn wr(ram:&mut [u8], p:u32, value:u32) {
	ram[p as usize..p as usize+4].copy_from_slice(&value.to_le_bytes());
}
fn set_text(ram:&mut [u8], p:u32, raw:&[u8]) {
	ram[p as usize..p as usize+raw.len()].copy_from_slice(raw);
	ram[p as usize+raw.len()] = 0;
}
fn widget(ram:&mut [u8], prefix:u32, id:u32, value:&[u8]) {
	let entry = 0x19021cc+id*8;
	let node = 0x1905000+id*512;
	wr(ram,entry,prefix+id);
	wr(ram,entry+4,node);
	wr(ram,node+12,1);
	wr(ram,node+60,node+128);
	set_text(ram,node+128,value);
}
fn activate(ram:&mut [u8], site:Site) {
	wr(ram,site.page,1);
	wr(ram,site.page+4,site.draw);
	wr(ram,site.page+12,site.input);
	wr(ram,site.page+24,1);
	wr(ram,site.ui+4,0x1900000);
	wr(ram,0x1900014,0);
	wr(ram,0x1900000,0x1901000);
	wr(ram,0x1901000,0x1902000);
	ram[0x19021cc..0x19041cc].fill(0);
}

#[test]
fn rejects_partial_allocations_and_unrelated_pages() {
	for kind in [Kind::Selector,Kind::Results,Kind::Ending,Kind::Sketchbook,Kind::Arena,Kind::Trophy,Kind::Map] {
		for base in [0,u32::MAX,0x46d018] { assert!(decode(&[],base,kind).is_none()); }
	}
	let mut ram = vec![0;0x104000];
	wr(&mut ram,4,0x100000);
	wr(&mut ram,0x100014,1);
	wr(&mut ram,0x100004,0x100100);
	wr(&mut ram,0x100100,0x100200);
	wr(&mut ram,0x1003cc,0x110023);
	wr(&mut ram,0x1003d0,0x100300);
	assert_eq!(crate::menu_sites::widgets::<46>(&ram,0,0x110000).unwrap()[35],0x100300);
	assert_eq!(crate::menu_sites::widgets::<46>(&ram,0,0x100000).unwrap()[35],0);
	wr(&mut ram,0x100014,5);
	assert!(crate::menu_sites::widgets::<46>(&ram,0,0x110000).is_none());
}

#[test]
fn local_map_uses_matching_streamed_selection_and_live_scissor() {
	let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../b48/q10.ram");
	let Ok(mut ram) = std::fs::read(path) else { return };
	let site = decode(&ram,0x46d018,Kind::Map).unwrap();
	assert_eq!((site.draw,site.input,site.page),(0x47c9c0,0x47ce88,0x1e02e0));
	let mut cache = crate::menu_sites::Photo::default();
	assert!(local_map::read(&ram,site,&mut cache).is_none());
	activate(&mut ram,site);
	widget(&mut ram,0x180000,7,b"Starship Phoenix, Outer Space");
	for (id,y) in [(2,0.785f32),(3,0.785),(8,0.825),(9,0.825)] {
		widget(&mut ram,0x180000,id,b"");
		wr(&mut ram,0x1905000+id*512+0x14,y.to_bits());
	}
	assert!(local_map::read(&ram,site,&mut cache).is_none(),"loading a different map");
	wr(&mut ram,0x1f2bb4,3);
	let v = local_map::read(&ram,site,&mut cache).unwrap();
	assert_eq!((v.title.as_str(),v.heading.as_str()),("MAP","Outer Space"));
	let Content::Map(data) = v.content else { panic!("wrong page") };
	let src = data.source();
	assert_eq!(src,[48.0/512.0,169.0/448.0,415.0/512.0,171.0/448.0]);
	wr(&mut ram,0x1d0010,(416<<16)|512);
	wr(&mut ram,site.gp+0x4274,1.0f32.to_bits());
	let v = local_map::read(&ram,site,&mut cache).unwrap();
	let Content::Map(data) = v.content else { panic!("wrong page") };
	assert_eq!(data.source(),[48.0/512.0,157.0/416.0,415.0/512.0,159.0/416.0]);
	wr(&mut ram,site.gp+0x4274,f32::NAN.to_bits());
	assert!(local_map::read(&ram,site,&mut cache).is_none(),"invalid dimensions");
	wr(&mut ram,site.gp+0x4274,1.0f32.to_bits());
	widget(&mut ram,0x180000,7,b"Stale location");
	assert!(local_map::read(&ram,site,&mut cache).is_none());
	widget(&mut ram,0x180000,7,b"Starship Phoenix, Outer Space");
	wr(&mut ram,site.draw+0x52c,0);
	assert!(local_map::read(&ram,site,&mut cache).is_none(),"different input handler");
}

#[test]
fn private_locator49_routes_the_selected_map() {
	let Some((mut ram,mut s,top,root)) = captured("locator49") else { return };
	assert_eq!((top,root),(0x1e02e0,0x46d018));
	let f = route(&mut s,&ram,top,root,|_|false).unwrap();
	assert_eq!(f.site.kind,Kind::Map);
	assert_eq!(coverage(Some(&f)),Coverage::Crop);
	assert_eq!((f.title.as_str(),f.heading.as_str()),("MAP","Outer Space"));
	let Content::Map(ref data) = f.content else { panic!("wrong page") };
	assert_eq!((data.location.as_str(),data.missions.as_str()),("Starship Phoenix","MISSIONS"));
	assert_eq!(data.image.as_ref().map(|p|(p.0,p.1)),Some((256,128)));
	// The live region includes the Phoenix labels and player marker, but
	// ends above the first row of stick hints in the 512-line GS capture.
	assert_eq!(data.source(),[48.0/512.0,169.0/448.0,415.0/512.0,171.0/448.0]);
	let rect = rac_engine::ui::prim::Rect::new(0.0,0.0,800.0,520.0);
	let map = rac_engine::ui::kit::area_map::Hole::fit(rect,data.source(),Some(data.aspect()));
	assert!((map.rect.w/map.rect.h-415.0/171.0).abs()<0.001);
	for (id,label) in [(0x1865,"VR Deck"),(0x1866,"Trophy Room"),(0x1867,"Armor Vendor"),(0x1868,"Weapons Vendor")] {
		assert_eq!(facts::label(&ram,f.site,id).as_deref(),Some(label));
	}
	assert!(route(&mut s,&ram,top+32,root,|_|true).is_none());
	wr(&mut ram,0x1f2bb4,2);
	assert!(route(&mut s,&ram,top,root,|_|true).is_none(),"different streamed map");
}

#[test]
fn private_crispy49_routes_current_challenge_and_raw_preview() {
	let Some((mut ram,mut s,top,root)) = captured("crispy49") else { return };
	assert_eq!((top,root),(0x1dff70,0x47e380));
	// The B48 capture log records this exact installed input hook.
	let hooked = |at| at==0x495378;
	assert!(route(&mut s,&ram,top,root,|_|false).is_none());
	let f = route(&mut s,&ram,top,root,hooked).unwrap();
	assert_eq!(f.site.kind,Kind::Arena);
	assert_eq!(coverage(Some(&f)),Coverage::Replace);
	assert_eq!((f.title.as_str(),f.heading.as_str()),("CHALLENGES","CRISPY CRITTER"));
	assert_eq!(f.rows,[("Completed".to_owned(),"0".to_owned()),("PRIZE:".to_owned(),"2000".to_owned())]);
	let Content::Arena(ref data) = f.content else { panic!("wrong page") };
	assert_eq!(data.slots,["THE TERRIBLE TWO","ROBOT RAMPAGE","CRISPY CRITTER","HEAT STREET","PRACTICE CHALLENGE"]);
	assert_eq!(data.vendor,"VENDOR");
	assert!(data.brief.contains("break away floors"));
	let list = data.list.unwrap();
	assert_eq!((list.first,list.selected,list.fresh,list.total,list.id),(0,2,3,5,12));
	assert_eq!(data.picture.as_ref().map(|p|(p.0,p.1)),Some((256,256)));
	// A stale photo can't replace the current one. The list still works.
	wr(&mut ram,0x234318+0x1c,14);
	let v = route(&mut s,&ram,top,root,hooked).unwrap();
	assert!(matches!(&v.content,Content::Arena(d) if d.picture.is_none()));
	wr(&mut ram,top,0);
	assert!(route(&mut s,&ram,top,root,hooked).is_none());
}

#[test]
fn private_arena_click_tracks_the_shown_row_and_button_only_once() {
	let Some((mut ram,mut s,top,root)) = captured("tour49_challenges").or_else(|| captured("crispy49")) else { return };
	let shown = route(&mut s,&ram,top,root,|_|true).unwrap();
	let Content::Arena(data) = &shown.content else { panic!("wrong page") };
	let list = data.list.unwrap();
	assert_eq!((list.first,list.selected,list.id),(0,2,12));
	assert_eq!(arena::click(data,220.0,282.0),Some(Action::Hover(1)));
	assert_eq!(arena::click(data,220.0,556.0),Some(Action::Vendor));
	assert_eq!(arena::click(data,670.0,326.0),None);
	// Restore q23's actual Robot Rampage controller and its prize string.
	ram[0x1de554] = 1;
	ram[0x1a34158] = 5;
	set_text(&mut ram,0x1e1710,b"6000");
	let moved = route(&mut s,&ram,top,root,|_|true).unwrap();
	assert_eq!(moved.heading,"ROBOT RAMPAGE");
	let mut scrolled = (*shown).clone();
	let Content::Arena(d) = &mut scrolled.content else { unreachable!() };
	d.list.as_mut().unwrap().first += 1;
	let scrolled = Arc::new(scrolled);
	for (x,y) in [(220.0,352.0),(page::PRIMARY.cx(),page::PRIMARY.cy())] {
		let action = arena::click(data,x,y).unwrap();
		assert_eq!(action,Action::Select);
		for (live,closed,physical,expected) in [
			(Some(&moved),false,0,0),(Some(&scrolled),false,0,0),(None,false,0,0),
			(Some(&shown),true,0,0),(Some(&shown),false,0,crate::menu_keys::CROSS),
			(Some(&shown),false,crate::pause_root::DOWN,crate::pause_root::DOWN),
			(Some(&moved),false,crate::menu_keys::CROSS,crate::menu_keys::CROSS),
		] {
			s.request = Some((shown.clone(),action));
			let mut buttons = physical;
			consume(&mut s,live,closed,&mut buttons);
			assert_eq!(buttons,expected);
			assert!(s.request.is_none() && s.pending.is_none());
			buttons = 0;
			consume(&mut s,Some(&shown),false,&mut buttons);
			assert_eq!(buttons,0,"no retry on return");
		}
	}
	// Ordinary Enter and the pad's physical Cross are passed through.
	for binding in [crate::menu_keys::RETAIL.confirm,crate::pause_root::CROSS] {
		let mut buttons = binding;
		consume(&mut s,Some(&moved),false,&mut buttons);
		assert_eq!(buttons,binding);
	}
}

pub(super) fn captured(run:&str) -> Option<(Vec<u8>,State,u32,u32)> {
	let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../runs").join(run).join("end.ram");
	let ram = std::fs::read(file).ok()?;
	let roots = crate::pause_root::scan_sig(&ram,&crate::modern_open::CODE_RANGES);
	let state = State { sites:collect_sites(&ram,&roots),..Default::default() };
	let mut finder = crate::pause_root::Finder::default();
	finder.up(&ram,0,1);
	let top = crate::pause_root::stack::Finder::default().top(&ram,0,1).unwrap();
	finder.adopt(&ram,top);
	Some((ram,state,top,finder.handler()))
}

#[test]
fn private_arena_controller_beneath_vendor_and_reported_selection() {
	let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../b49/player/quick_0023.r3s");
	let Ok(bytes) = std::fs::read(path) else { return };
	let save = crate::states::unpack(&bytes).unwrap();
	let (_,mut ram) = save.files.into_iter().find(|f| f.0=="eeMemory.bin").unwrap();
	let site = decode(&ram,0x47e380,Kind::Arena).unwrap();
	assert_eq!((site.draw,site.input,site.page),(0x495230,0x495378,0x1dff70));
	assert!(facts::read(&ram,site).is_none(),"vendor owns the live picture");
	// Reactivate only the page record. The original widget list has already
	// been destroyed, but both controller masks and selection are still live.
	wr(&mut ram,site.page,1);
	let v = facts::read(&ram,site).unwrap();
	assert_eq!((v.title.as_str(),v.heading.as_str()),("CHALLENGES","ROBOT RAMPAGE"));
	assert_eq!(v.rows[1].1,"6000");
	let Content::Arena(data) = v.content else { panic!("wrong page") };
	assert_eq!(data.vendor,"VENDOR");
	assert_eq!(data.slots,["THE TERRIBLE TWO","ROBOT RAMPAGE","CRISPY CRITTER","HEAT STREET","PRACTICE CHALLENGE"]);
	let list = data.list.unwrap();
	assert_eq!((list.first,list.selected,list.fresh,list.total,list.id),(0,1,3,5,5));
	assert_eq!(arena::hit(&data,220.0,352.0),Some(2));
	assert!(arena::hit(&data,660.0,352.0).is_none());
	ram[0x1de554] += 1;
	assert!(facts::read(&ram,site).is_none(),"cursor moved before the page refreshed");
	ram[0x1a34158] = 12;
	set_text(&mut ram,0x1e1710,b"2000");
	let v = facts::read(&ram,site).unwrap();
	assert_eq!(v.heading,"CRISPY CRITTER");
	assert_eq!(v.rows,[("Completed".to_owned(),"0".to_owned()),("PRIZE:".to_owned(),"2000".to_owned())]);
	let Content::Arena(data) = v.content else { panic!("wrong page") };
	assert!(data.brief.contains("break away floors"));
	assert_eq!(data.list.unwrap().selected,2);
	ram[0x1a3415a] += 1;
	assert!(facts::read(&ram,site).is_none(),"list count disagrees with mask");
	ram[0x1a3415a] -= 1;
	set_text(&mut ram,0x1e1708,b"1");
	assert!(facts::read(&ram,site).is_none(),"completion buffer still belongs to another row");
	set_text(&mut ram,0x1e1708,b"0");
	wr(&mut ram,0x3c15bc,0);
	assert!(facts::read(&ram,site).is_none(),"different refresh callback");
}

#[test]
fn private_phoenix_code_with_synthetic_page_states() {
	let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../b48/q10.ram");
	let Ok(mut ram) = std::fs::read(path) else { return };
	let root = 0x46d018;
	let selector = decode(&ram,root,Kind::Selector).unwrap();
	assert_eq!((selector.page,selector.ui,selector.bank,selector.count),(0x1e04d0,0x1e0f60,0x1df640,0x2e531c));
	assert!(facts::read(&ram,selector).is_none());
	activate(&mut ram,selector);
	wr(&mut ram,selector.gp-0x3730,0);
	wr(&mut ram,selector.gp-0x3848,1);
	widget(&mut ram,0x110000,0x23,b"Issue \x012: Arriba Amoeba!");
	widget(&mut ram,0x110000,0x2c,b"NOT COMPLETED");
	let f = facts::read(&ram,selector).unwrap();
	assert!(matches!(f.content, Content::Issue {selected:1,locked:false,..}));
	widget(&mut ram,0x110000,0x2c,b"COMPLETE PREVIOUS COMIC TO PLAY");
	assert!(matches!(facts::read(&ram,selector).unwrap().content,Content::Issue {locked:true,..}));
	wr(&mut ram,selector.gp-0x3848,2);
	assert!(facts::read(&ram,selector).is_none(), "prior selection's text");
	wr(&mut ram,selector.gp-0x3730,1);
	assert!(facts::read(&ram,selector).is_none(), "dialog not ready");
	let results = decode(&ram,root,Kind::Results).unwrap();
	activate(&mut ram,results);
	wr(&mut ram,0x1e00d4,3);
	for (i,s) in [(6,"47"),(7,"Tokens"),(10,"450"),(11,"Reward"),(12,"4:26"),(13,"Time")] {
		widget(&mut ram,0x100000,i,s.as_bytes());
	}
	let f = facts::read(&ram,results).unwrap();
	assert_eq!(f.rows[1],("Reward".to_owned(),"450".to_owned()));
	wr(&mut ram,0x1e00d4,4);
	assert!(facts::read(&ram,results).is_none());
	let ending = decode(&ram,root,Kind::Ending).unwrap();
	activate(&mut ram,ending);
	ram[(ending.gp-0x4560) as usize] = 2;
	let done = ending.gp-0x35c4;
	for p in [done-4,done,done+4] { wr(&mut ram,p,0); }
	for (i,t) in [(8,"Challenge"),(12,"Timewarp"),(16,"Start challenge mode?")] {
		wr(&mut ram,done+i,0x1909000+32*i);
		set_text(&mut ram,0x1909000+32*i,t.as_bytes());
	}
	wr(&mut ram,done+24,0x20);
	wr(&mut ram,done+28,0x80);
	let f = facts::read(&ram,ending).unwrap();
	assert!(matches!(f.content,Content::Question {done:p,..} if p==done));
	wr(&mut ram,done,1);
	assert!(facts::read(&ram,ending).is_none());
	let gallery = decode(&ram,root,Kind::Sketchbook).unwrap();
	activate(&mut ram,gallery);
	let mut cache = crate::menu_sites::Photo::default();
	wr(&mut ram,gallery.gp-0x33b0,0);
	wr(&mut ram,gallery.gp-0x33a8,1);
	wr(&mut ram,gallery.gp-0x33a4,0x500004);
	widget(&mut ram,0x500000,4,b"");
	let node = 0x1905800;
	let loader = 0x1910000;
	let image = 0x1911000;
	wr(&mut ram,node+0x50,loader);
	wr(&mut ram,node+0x48,2);
	wr(&mut ram,loader,2);
	wr(&mut ram,loader+0x10,image);
	wr(&mut ram,loader+0x1c,0);
	for (i,w) in [0x50494632,0x428,4,2,0x13].into_iter().enumerate() { wr(&mut ram,image+i as u32*4,w); }
	assert!(facts::sketchbook(&ram,gallery,&mut cache).is_none(),"old image still streaming");
	wr(&mut ram,loader+0x1c,1);
	let f = facts::sketchbook(&ram,gallery,&mut cache).unwrap();
	assert!(matches!(f.content,Content::Sketch {selected:1,total:25,image} if image.2.len()==32));
	let arena = decode(&ram,root,Kind::Arena).unwrap();
	activate(&mut ram,arena);
	let phase = arena.gp.wrapping_add(imm(rd(&ram,arena.draw+0x14c).unwrap())) as usize;
	ram[phase] = 0;
	for (id,t) in [(7,"Challenges"),(15,"First"),(18,"Brief"),(36,"First"),(37,"Second"),(10,"Vendor"),
		(31,"Prize"),(30,"1000")] { widget(&mut ram,0x470000,id,t.as_bytes()); }
	let node = 0x1905000+18*512;
	wr(&mut ram,node+0x74,node+128);
	let f = facts::read(&ram,arena).unwrap();
	assert_eq!(f.rows[0].1,"1000");
	ram[phase] = 1;
	assert!(facts::read(&ram,arena).is_none());
}
