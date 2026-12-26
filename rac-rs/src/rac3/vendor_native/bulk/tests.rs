use super::*;
use ee_oracle::mem::Mem;

fn sample() -> (Cpu, Site, Facts) {
	let mut c = Cpu::new(Mem::new());
	let s = Site {
		handler: 0x500000, base: 0x210000, items: 0x230000, timer: 0x220000,
		bank: 0, len: 0, quantity: 0, answer: 0, close: 0, stop: 0, refresh: 0x510000,
		bulk: Some(Dispatch { callback: 0x500000-0x1520, rebuild: 0x520000, sound: 0x530000 }),
	};
	let f = Facts { count: 4, sel: 2, cost: 20, bolts: 45, ammo: true, confirm: true, ..Default::default() };
	for (offset, value) in [(0,1), (8,1), (0x28,0x145000), (0x80,2), (0x84,1),
		(0x740,4), (0x754,20), (0x150+2*20,0x10000)] {
		c.mem.wr32(s.base+offset,value);
	}
	c.mem.wr32(shop::BOLTS,45);
	c.pc = s.bulk.unwrap().callback;
	c.s(31,(s.handler-0x11c) as u64);
	(c,s,f)
}

#[test]
fn only_the_owned_bulk_dispatch_waits() {
	let (mut c,s,mut f) = sample();
	assert!(!owns(&c,s,None), "Classic");
	f.confirm = false;
	assert!(owns(&c,s,Some(&f)), "opening field");
	f.confirm = true;
	assert!(owns(&c,s,Some(&f)), "restored dialog");
	for (offset, bad) in [(0,2), (8,0), (0x50,3), (0x80,0), (0x84,2), (0x740,1),
		(0x754,0), (0x150+2*20,0), (0x150+2*20,0x1010000)] {
		let old = c.mem.rd32(s.base+offset);
		c.mem.wr32(s.base+offset,bad);
		assert!(!owns(&c,s,Some(&f)), "offset {offset:#x}");
		c.mem.wr32(s.base+offset,old);
	}
	f.ammo = false;
	assert!(!owns(&c,s,Some(&f)), "individual item");
	f.ammo = true;
	c.s(31,0);
	assert!(!owns(&c,s,Some(&f)), "unrelated caller");
}

#[test]
fn cancel_and_stale_answers_do_nothing_to_payment_or_sound() {
	let (mut c,s,f) = sample();
	let none = |_: &mut Cpu, _: u32, _: &[u32]| -> u32 { panic!("unexpected retail call") };
	c.mem.wr32(s.base+0x754,21);
	answer(&mut c,s,&f,true,none);
	assert_eq!(c.mem.rd32(shop::BOLTS),45);
	c.mem.wr32(s.base+0x754,20);
	c.mem.wr32(shop::BOLTS,19);
	answer(&mut c,s,&f,true,none);
	assert_eq!(c.mem.rd32(s.base+0x84),1);
	answer(&mut c,s,&f,false,none);
	assert_eq!(c.mem.rd32(s.base+0x84),0);
	assert_eq!(c.mem.rd32(shop::BOLTS),19);
	assert_eq!(c.mem.rd32(s.timer),0);
}

fn confirm_once(c: &mut Cpu,s: Site,f: &Facts) {
	let d = s.bulk.unwrap();
	let object = c.mem.rd32(s.base+0x28);
	let mut calls = Vec::new();
	for _ in 0..2 {
		answer(c,s,f,true,|_,target,args| { calls.push((target,args.to_vec())); 0 });
	}
	assert_eq!(calls, [(d.rebuild,vec![0]), (d.sound,vec![7,0x11,object]), (s.refresh,vec![])]);
	assert_eq!(c.mem.rd32(shop::BOLTS),f.bolts as u32-f.cost);
	assert_eq!(c.mem.rd32(s.timer),100);
	assert_eq!(c.mem.rd32(s.base+0x84),0);
	assert!(!owns(c,s,Some(f)));
}

#[test]
fn one_confirm_pays_once_and_preserves_overfilled_and_unowned_items() {
	let (mut c,s,f) = sample();
	for i in 1..=3 {
		c.mem.wr8(0x142ca0+i,u8::from(i<3));
		c.mem.wr8(0x1425c0+i,1);
	}
	c.mem.wr32(s.items+240+0x84,2);
	c.mem.wr32(s.items+240+0x88,10<<16);
	c.mem.wr32(0x1427f0+8,15);
	confirm_once(&mut c,s,&f);
	assert_eq!(c.mem.rd32(0x1427f0+4),10);
	assert_eq!(c.mem.rd32(0x1427f0+8),15);
	assert_eq!(c.mem.rd32(0x1427f0+12),0);
}

#[test]
fn quick_0023_pending_bulk_when_available() {
	let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../b49/player/quick_0023.r3s");
	let Ok(bytes) = std::fs::read(path) else { return };
	let save = crate::states::unpack(&bytes).unwrap();
	assert_eq!(save.field,21377);
	let (_,ram) = save.files.into_iter().find(|(name,_)| name=="eeMemory.bin").unwrap();
	let s = crate::vendor_native::discover(&ram).unwrap();
	let f = shop::read(&ram,s).unwrap();
	assert_eq!((s.handler,s.base),(0x4bc3c0,0x2422c0));
	assert!(f.confirm && f.ammo && f.can_buy());
	assert_eq!((f.sel,f.count,f.cost,f.bolts),(2,8,476,43700));
	let d = s.bulk.unwrap();
	assert_eq!((d.callback,d.sound),(0x4baea0,0x4a9a50));
	assert_eq!(rd(&ram,rd(&ram,0x1d52fc).unwrap()+0x1c4),Some(0));
	let object = rd(&ram,s.base+0x28);
	let voices = (0..24).map(|i| 0x1a30b0+(i<<7))
		.filter(|&p| rd(&ram,p+0xdc)==object && rd(&ram,p+0xca).unwrap()&65535==7).count();
	assert_eq!(voices,22);
	let mut c = Cpu::new(Mem::new());
	c.mem.ram[..ram.len()].copy_from_slice(&ram);
	c.pc = d.callback;
	c.s(31,(s.handler-0x11c) as u64);
	assert!(owns(&c,s,Some(&f)));
	confirm_once(&mut c,s,&f);
	assert_eq!(c.mem.rd32(0x1427f0+39*4),40);
	assert_eq!(c.mem.rd32(0x1427f0+47*4),200);
	for offset in [0x124,0x1364,0x1360] {
		let p = s.handler-offset;
		c.mem.wr32(p,0);
		let unknown = crate::vendor_native::decode(&c.mem.ram,s.handler).unwrap();
		assert!(!unknown.supports_bulk());
		c.mem.wr32(p,rd(&ram,p).unwrap());
	}
}
