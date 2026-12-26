use super::*;

#[test]
fn island_strike_keeps_the_same_brief_after_the_vendor_reorders_widgets() {
	let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../runs/probe53_return");
	if !dir.is_dir() { return; }
	let mut cache = Photo::default();
	let mut stack = crate::pause_root::stack::Finder::default();
	let mut expected = None;
	for field in [39,219] {
		let mut ram = std::fs::read(dir.join(format!("ram_{field}.bin"))).unwrap();
		let site = decode(&ram,stack.top(&ram,field,1).unwrap()).unwrap();
		let node = crate::menu_sites::widgets::<24>(&ram,site.ui,0x1a0000).unwrap()[17];
		assert_eq!(rd(&ram,node+0x2c).unwrap() > node,field==39);
		let facts = facts::read(&ram,site,&mut cache).unwrap();
		assert_eq!((facts.rows.len(),facts.selected),(5,4));
		assert_eq!(facts.amount,"20000");
		assert_eq!(facts.part,"ISLAND STRIKE, Part 4");
		assert!(facts.brief.starts_with("The Rangers have succeeded"));
		assert_eq!(expected.get_or_insert_with(||facts.brief.clone()),&facts.brief);
		assert!(facts.picture.is_some());
		ram[node as usize+0x2c..node as usize+0x30].fill(0xff);
		assert!(facts::read(&ram,site,&mut cache).is_none());
	}
}

#[test]
fn rejects_pause_or_incomplete_page() {
	let empty = vec![0; 2048];
	assert_eq!(decode(&empty, u32::MAX), None);
	assert_eq!(decode(&empty, 32), None);
	let bogus = Site { page: 0, input: 0, list: 0, ui: 0, planets:None };
	assert!(facts::read(&empty, bogus, &mut Photo::default()).is_none());
}

#[test]
fn private_galactic_map_code_and_live_picker_records() {
	let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../b48/q10.ram");
	let Ok(mut ram) = std::fs::read(path) else { return };
	let wr = |mem:&mut [u8],p:u32,v:u32| mem[p as usize..p as usize+4].copy_from_slice(&v.to_le_bytes());
	let draw = 0x46d018+0xab80;
	let top = 0x1e01f0;
	wr(&mut ram,top,1);
	wr(&mut ram,top+4,draw);
	wr(&mut ram,top+12,draw+0x858);
	let s = decode(&ram,top).unwrap();
	assert_eq!((s.ui,s.list,s.planets),(0x1e0f60,0x2349e8,Some(0x231fd8)));
	for (a,v) in [(s.list+4,0),(s.list+8,1),(s.list+12,2),(s.list+20,1),(s.list+0xb0,0x1900000),
		(s.ui+4,0x1901000),(0x1901014,0),(0x1901000,0x1902000),(0x1902000,0x1903000)] {
		wr(&mut ram,a,v);
	}
	ram[0x19031cc..0x19051cc].fill(0);
	for (i,id) in [5,40].into_iter().enumerate() {
		wr(&mut ram,0x19031cc+i as u32*8,0x130000+id);
		wr(&mut ram,0x19031d0+i as u32*8,0x1906000+i as u32*128);
		let row = s.planets.unwrap()+i as u32*0xb0;
		wr(&mut ram,row,i as u32+1);
		wr(&mut ram,row+4,1);
		wr(&mut ram,row+0x55,0);
		wr(&mut ram,row+0xa8,0x2ea140+i as u32*36);
		wr(&mut ram,0x1900000+i as u32*0x44,65+i as u32);
	}
	let mut cache = Photo::default();
	let f = facts::read(&ram,s,&mut cache).unwrap();
	assert_eq!((f.title.as_str(),f.vendor.as_str(),f.selected),("GALACTIC MAP","MISSIONS",1));
	assert!(f.galaxy.is_some());
	wr(&mut ram,0x2ea148,f32::NAN.to_bits());
	assert!(facts::read(&ram,s,&mut cache).is_none());
	wr(&mut ram,draw+0x157c,0);
	assert!(decode(&ram,top).is_none());
}

#[test]
#[ignore = "requires local battleprobe46.ram"]
fn captured_battle_picker() {
	let mut ram = std::fs::read(std::env::var_os("RAC3_BATTLE_RAM").unwrap()).unwrap();
	let mut stack = crate::pause_root::stack::Finder::default();
	let top = stack.top(&ram, 406, 1).unwrap();
	let s = decode(&ram, top).unwrap();
	assert_eq!(s.input, 0x48edb8 + DRAW_FROM_ROOT + 0x4e0);
	let mut cache = Photo::default();
	let f = facts::read(&ram, s, &mut cache).unwrap();
	assert_eq!(f.title, "BATTLE MISSIONS");
	assert_eq!((f.rows.len(), f.selected), (5, 4));
	assert_eq!(f.rows[f.selected].name, "Under the Gun");
	assert_eq!(f.rows.iter().filter(|r| r.done).count(), 3);
	assert_eq!(f.part, "IRON SHIELD, Part 4");
	assert!(f.brief.contains("repair crew"));
	assert_eq!(f.amount, "7500");
	assert_eq!(f.vendor, "VENDOR");
	let img = f.picture.unwrap();
	assert_eq!((img.0, img.1, img.2.len()), (256, 256, 256*256*4));
	ram[s.input as usize + 0x20] ^= 1;
	assert_eq!(decode(&ram, top), None);
	ram[s.list as usize + 8] = 0xff;
	assert!(facts::read(&ram, s, &mut cache).is_none());
}
