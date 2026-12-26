use super::{Content, Kind, Site, View, imm, nh, rd};
use crate::menu_sites::widgets;

pub(super) fn text(ram:&[u8], p:u32, keys:Option<(&str,&str)>) -> Option<String> {
	let b = ram.get(p as usize..)?;
	let b = &b[..b.len().min(1024)];
	let raw = b.get(..b.iter().position(|&x| x == 0)?)?;
	let mut out = String::new();
	let mut start = 0;
	for (i,&c) in raw.iter().enumerate() {
		if c == 0x80 || (i>0 && raw[i-1]==0x80) || !matches!(c,1|10|13|0x11|0x13) { continue; }
		out.push_str(&crate::l10n::text(&raw[start..i]));
		match (c,keys) {
			(0x11,Some((a,_))) => out.push_str(a),
			(0x13,Some((_,b))) => out.push_str(b),
			(1,_) if raw.get(i+1).is_some_and(u8::is_ascii_digit) => out.push('#'),
			_ => out.push(' '),
		}
		start = i+1;
	}
	out.push_str(&crate::l10n::text(&raw[start..]));
	let s = out.split_whitespace().collect::<Vec<_>>().join(" ");
	(!s.is_empty()).then_some(s)
}

pub(super) fn visible(ram:&[u8], node:u32) -> Option<String> {
	if node==0 || rd(ram,node+12)? & 1 == 0 { return None; }
	text(ram,rd(ram,node+60)?,None)
}

/// The word of one of our buttons (`l10n::button`).
pub(super) fn button(ram:&[u8], p:u32) -> Option<String> {
	crate::l10n::button(ram,p).filter(|s| !s.is_empty())
}

pub(super) fn button_label(ram:&[u8], s:Site, id:u32) -> Option<String> {
	button(ram,label_ptr(ram,s,id)?)
}

pub(super) fn label_ptr(ram:&[u8], s:Site, id:u32) -> Option<u32> {
	bank_ptr(ram,s.bank,s.count,id)
}

pub(super) fn bank_ptr(ram:&[u8], bank:u32, count:u32, id:u32) -> Option<u32> {
	let p = rd(ram,bank)?;
	let n = rd(ram,count)?;
	if !(1..=8192).contains(&n) || p.checked_add(16*n)? as usize > ram.len() { return None; }
	let row = (0..n).map(|i| p+i*16).find(|&at| rd(ram,at+4)==Some(id))?;
	rd(ram,row)
}

pub(super) fn label(ram:&[u8], s:Site, id:u32) -> Option<String> {
	text(ram,label_ptr(ram,s,id)?,None)
}

// Both questions use the same dialog handler. Check the original input
// masks, open flag, both result stores and the live pointers to all text.
fn question(ram:&[u8], s:Site, call:u32) -> Option<View> {
	let r = |a| rd(ram,a).unwrap_or_default();
	if r(call)>>26 != 3 { return None; }
	let d = nh::jal_of(&r,call);
	let a = r(d+0x5c);
	let b = r(d+0x64);
	if a>>16 != 0xaf91 || b>>16 != 0xaf91 || r(d+0x78)!=a
		|| r(d+0x7c)!=(0xaf820000|(b&65535)) || r(d+0x74)!=0x24020002 { return None; }
	let done = s.gp.wrapping_add(imm(a));
	let ending = s.kind==Kind::Ending;
	let masks = if ending { (0x20,0x80) } else { (0x40,0x10) };
	if done & 3 != 0 || done+4 != s.gp.wrapping_add(imm(b)) || rd(ram,done)? != 0
		|| rd(ram,done+4)? != 0 || rd(ram,done-4)? != 0
		|| r(d+0x48)>>16 != 0x8f82 || r(d+0x68)>>16 != 0x8f82
		|| (rd(ram,s.gp.wrapping_add(imm(r(d+0x48))))?,rd(ram,s.gp.wrapping_add(imm(r(d+0x68))))?) != masks { return None; }
	let first = button(ram,rd(ram,done+8)?)?;
	let second = button(ram,rd(ram,done+12)?)?;
	let prompt = text(ram,rd(ram,done+16)?,Some(("○","□")))?;
	let title = if ending { first.clone() } else { label(ram,s,0x14ec)? };
	Some(View {site:s,title,heading:String::new(),rows:vec![],content:Content::Question {first,second,prompt,done}})
}

fn selector(ram:&[u8], s:Site) -> Option<View> {
	let i = s.input;
	let r = |a| rd(ram,a).unwrap_or_default();
	if r(i+0x38)>>16 != 0x8f90 || r(i+0x164)>>16 != 0x8f90 || r(i+0x178)>>16 != 0x2793
		|| r(i+0x318)!=0x34840023 || r(i+0x75c)!=0x30420080 || r(i+0x7c4)!=0x30420040 { return None; }
	let selected = rd(ram,s.gp.wrapping_add(imm(r(i+0x164))))?;
	if selected>=5 { return None; }
	match rd(ram,s.gp.wrapping_add(imm(r(i+0x38))))? {
		0 => {},
		2 => return question(ram,s,i+0xbc),
		_ => return None,
	}
	let names = s.gp.wrapping_add(imm(r(i+0x178)));
	let title = label(ram,s,0x14ec)?;
	let heading = label(ram,s,rd(ram,names+4*selected)?)?;
	let nodes = widgets::<46>(ram,s.ui,0x110000)?;
	if visible(ram,nodes[0x23])? != heading { return None; }
	let message = visible(ram,nodes[0x2c]).unwrap_or_default();
	let locked = !message.is_empty() && message==label(ram,s,0x1873)?;
	let mut rows = vec![];
	if message.is_empty() {
		for k in [0x24,0x26,0x28,0x2a] {
			rows.push((visible(ram,nodes[k])?, visible(ram,nodes[k+1])?));
		}
	}
	Some(View {site:s,title,heading,rows,content:Content::Issue {selected:selected as usize,message,locked}})
}

fn results(ram:&[u8], s:Site) -> Option<View> {
	let i = s.input;
	let r = |a| rd(ram,a).unwrap_or_default();
	if r(i+0x1c)>>16 != 0x3c03 || r(i+0x20)>>16 != 0x8c63 || r(i+0x2cc)!=0x30420040
		|| r(s.draw+0x240)!=0x24041645 || r(s.draw+0x290)!=0x24041646 || r(s.draw+0x2e0)!=0x24040f07
		|| !(2..=3).contains(&rd(ram,nh::hi_lo(&r,i+0x1c,i+0x20))?) { return None; }
	let nodes = widgets::<14>(ram,s.ui,0x100000)?;
	let mut rows = vec![];
	for k in [6,10,12] {
		rows.push((visible(ram,nodes[k+1])?,visible(ram,nodes[k])?));
	}
	Some(View {site:s,title:label(ram,s,0x14ec)?,heading:String::new(),rows,content:Content::Result})
}

pub(super) fn active(ram:&[u8], s:Site) -> Option<()> {
	(rd(ram,s.page)?==1 && rd(ram,s.page+4)?==s.draw && rd(ram,s.page+12)?==s.input
		&& rd(ram,s.page+24)?==1).then_some(())
}

// The gallery has three image loaders. The game rotates the center widget
// on L1/R1. Never show a neighbor or an old PIF during a streaming delay.
pub(super) fn sketchbook(ram:&[u8], s:Site, cache:&mut crate::menu_sites::Photo) -> Option<View> {
	active(ram,s)?;
	let d = s.draw;
	let r = |a|rd(ram,a).unwrap_or_default();
	if r(d+0x98)!=0x240401c4 || r(d+0x308)!=0x24040018 || r(d+0x30c)>>16!=0x3c03
		|| r(d+0x318)>>16!=0x2463 || r(d+0x31c)>>16!=0xaf82 || r(d+0x390)>>16!=0xaf82
		|| r(d+0x404)>>16!=0x8f83 || rd(ram,s.gp.wrapping_add(imm(r(d+0x404))))?!=0 { return None; }
	let table = nh::hi_lo(&r,d+0x30c,d+0x318);
	if !(0x100000..0x400000).contains(&table) { return None; }
	let selected = rd(ram,s.gp.wrapping_add(imm(r(d+0x31c))))?;
	let total = (0..=128).find(|i| rd(ram,table+i*24)==Some(0))?;
	if selected >= total { return None; }
	let center = rd(ram,s.gp.wrapping_add(imm(r(d+0x390))))?.checked_sub(0x500000)?;
	if !(3..=5).contains(&center) { return None; }
	let nodes = widgets::<10>(ram,s.ui,0x500000)?;
	let widget = nodes[center as usize];
	let index = rd(ram,table+selected*24+8)?.checked_add(1)?;
	if widget==0 || rd(ram,widget+0x48)?!=index { return None; }
	let image = cache.read(ram,widget)?;
	Some(View {site:s,title:label(ram,s,0x1c4)?,heading:String::new(),rows:vec![],
		content:Content::Sketch {selected,total,image}})
}

#[cfg(test)]
pub(super) fn read(ram:&[u8], s:Site) -> Option<View> {
	read_cached(ram,s,&mut Default::default())
}

pub(super) fn read_cached(ram:&[u8], s:Site, cache:&mut crate::menu_sites::Photo) -> Option<View> {
	active(ram,s)?;
	match s.kind {
		Kind::Arena => super::arena::read(ram,s,cache),
		Kind::Sketchbook | Kind::Trophy | Kind::Map => None,
		Kind::Selector => selector(ram,s),
		Kind::Results => results(ram,s),
		Kind::Ending => {
			let d = s.draw;
			let r = |a|rd(ram,a).unwrap_or_default();
			if r(d-0x108)>>16 != 0x9390 || r(d-0xac)!=0x24040f08 || r(d-0x84)!=0x24040020 || r(d-0x7c)!=0x24050080
				|| *ram.get(s.gp.wrapping_add(imm(r(d-0x108))) as usize)? != 2
				|| rd(ram,nh::hi_lo(&r,d-0x158,d-0x154))? & 1 != 0 { return None; }
			question(ram,s,d-0x64)
		}
	}
}
